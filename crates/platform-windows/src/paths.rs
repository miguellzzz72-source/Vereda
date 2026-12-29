//! Caminhos que realmente ficam nesta máquina.
//!
//! Só abrir um caminho de rede já pode entregar a senha do Windows a quem controla
//! o servidor. Uma letra de unidade, um atalho ou uma junção podem levar à rede sem
//! que o texto mostre, então cada pedaço é conferido **sem** seguir o atalho.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use vereda_platform::{PlatformError, is_network_path};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, QueryDosDeviceW};
use windows::core::HSTRING;

use crate::failure::backend;

/// Atalhos dentro de atalhos antes de desistir.
const MAX_LINKS: u32 = 16;
/// Valores de `GetDriveTypeW`.
const NO_SUCH_DRIVE: u32 = 1;
const REMOTE_DRIVE: u32 = 4;

/// Unidade e pastas, sem `.` nem `..`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Local {
    drive: char,
    parts: Vec<String>,
}

impl Local {
    fn root(&self) -> PathBuf {
        PathBuf::from(format!("{}:\\", self.drive))
    }
}

/// `con`, `com1.txt` e outros abrem um dispositivo, e não um arquivo.
fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end();
    let stem = stem.to_lowercase();
    let numbered = |prefix: &str| {
        let rest = stem.strip_prefix(prefix).map(|rest| rest.chars());
        rest.is_some_and(|mut rest| {
            let number = rest.next();
            number.is_some_and(|c| matches!(c, '0'..='9' | '¹' | '²' | '³'))
                && rest.next().is_none()
        })
    };
    matches!(
        stem.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    ) || numbered("com")
        || numbered("lpt")
}

/// Só o texto, sem olhar o disco.
///
/// Recusa formas que o Windows interpreta de outro jeito, como `a.exe::$DATA` ou
/// `a.exe.`: a política avaliou o texto como ele é.
fn parse(path: &Path) -> Result<Local, PlatformError> {
    if is_network_path(path) {
        return Err(PlatformError::NetworkPath);
    }
    let odd = PlatformError::UnsupportedAction;
    let text = path.to_str().ok_or(odd.clone())?;
    let mut chars = text.chars();
    let (drive, colon, separator) = (chars.next(), chars.next(), chars.next());
    let (Some(drive), Some(':'), Some('\\' | '/')) = (drive, colon, separator) else {
        return Err(odd);
    };
    if !drive.is_ascii_alphabetic() {
        return Err(odd);
    }
    let mut parts: Vec<String> = Vec::new();
    for part in chars.as_str().split(['\\', '/']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ if part.ends_with(['.', ' ']) => return Err(odd),
            _ if part.contains(|c: char| c.is_control() || "<>:\"|?*".contains(c)) => {
                return Err(odd);
            }
            _ if is_device(part) => return Err(PlatformError::NetworkPath),
            _ => parts.push(part.to_owned()),
        }
    }
    Ok(Local {
        drive: drive.to_ascii_uppercase(),
        parts,
    })
}

/// Para onde a letra aponta, como `\Device\HarddiskVolume3` ou `\??\C:\pasta`.
fn device_of(drive: char) -> Option<String> {
    let mut buffer = [0u16; 2048];
    // SAFETY: o sistema escreve no máximo o tamanho de `buffer`.
    let length = unsafe { QueryDosDeviceW(&HSTRING::from(format!("{drive}:")), Some(&mut buffer)) };
    if length == 0 {
        return None;
    }
    let end = buffer.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end]))
}

fn is_network_device(device: &str) -> bool {
    let device = device.to_lowercase();
    [
        r"\??\unc",
        r"\device\mup",
        r"\device\lanmanredirector",
        r"\device\webdavredirector",
        r"\device\rdpdr",
    ]
    .iter()
    .any(|prefix| device.starts_with(prefix))
}

/// Confere a letra e devolve o caminho em que ela realmente está.
fn check_drive(path: Local, links: u32) -> Result<Local, PlatformError> {
    let device = device_of(path.drive).ok_or(PlatformError::PathNotFound)?;
    if is_network_device(&device) {
        return Err(PlatformError::NetworkPath);
    }
    // Criada com `subst`: vale o que estiver por trás dela.
    if let Some(folder) = device.strip_prefix(r"\??\") {
        if links == 0 {
            return Err(backend("atalhos demais no caminho"));
        }
        // `subst X: C:\` guarda `\??\C:` com ou sem a barra.
        let mut base = parse(Path::new(&format!("{folder}\\")))?;
        base.parts.extend(path.parts);
        return check_drive(base, links - 1);
    }
    let root = HSTRING::from(path.root().as_os_str());
    // SAFETY: só consulta o tipo da unidade.
    match unsafe { GetDriveTypeW(&root) } {
        REMOTE_DRIVE => Err(PlatformError::NetworkPath),
        NO_SUCH_DRIVE => Err(PlatformError::PathNotFound),
        _ => Ok(path),
    }
}

fn read_error(error: &std::io::Error) -> PlatformError {
    match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename => {
            PlatformError::PathNotFound
        }
        ErrorKind::PermissionDenied => backend("sem acesso a esta pasta ou arquivo"),
        _ => backend("falha ao ler o caminho"),
    }
}

/// O caminho final, com atalhos resolvidos, se ele existe e fica nesta máquina.
///
/// Pastas em que um disco sem letra foi montado também são recusadas.
pub(crate) fn local(path: &Path) -> Result<PathBuf, PlatformError> {
    resolve(parse(path)?, MAX_LINKS)
}

/// Como [`local`], mas só aceita o caminho escrito **exatamente** como o item é.
///
/// A política avalia o risco pelo texto. `mal.exe\\`, `mal.exe\\.`, um nome curto
/// (`MAL~1.SET`) ou um atalho `nota.txt` que leva a `mal.exe` mostrariam a ela uma
/// coisa e abririam outra.
pub(crate) fn exact(path: &Path) -> Result<PathBuf, PlatformError> {
    let text = path.to_str().ok_or(PlatformError::UnsupportedAction)?;
    // `is_network_path` ignora espaços no começo; aqui eles são recusados depois.
    let mut parts = text.split(['\\', '/']);
    if !is_network_path(path) && parts.any(|part| matches!(part, "." | "..")) {
        return Err(PlatformError::UnsupportedAction);
    }
    let real = local(path)?;
    if real.is_dir() {
        return Ok(real);
    }
    // Uma barra no fim promete uma pasta.
    if text.ends_with(['\\', '/']) {
        return Err(PlatformError::UnsupportedAction);
    }
    // Seguro: `real` já foi conferido e fica nesta máquina. Devolve o nome longo.
    let stored = std::fs::canonicalize(&real).map_err(|e| read_error(&e))?;
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_lowercase());
    (name(&stored).is_some() && name(&stored) == name(path))
        .then_some(real)
        .ok_or(PlatformError::UnsupportedAction)
}

fn resolve(path: Local, links: u32) -> Result<PathBuf, PlatformError> {
    let path = check_drive(path, links)?;
    let mut current = path.root();
    for (index, part) in path.parts.iter().enumerate() {
        let next = current.join(part);
        // Não segue atalhos: tudo antes de `part` já foi conferido.
        let info = std::fs::symlink_metadata(&next).map_err(|e| read_error(&e))?;
        if !info.file_type().is_symlink() {
            current = next;
            continue;
        }
        if links == 0 {
            return Err(backend("atalhos demais no caminho"));
        }
        let target = std::fs::read_link(&next).map_err(|e| read_error(&e))?;
        if is_network_path(&target) {
            return Err(PlatformError::NetworkPath);
        }
        // `join` troca o caminho inteiro quando o destino é absoluto.
        let mut rest = parse(&current.join(target))?;
        rest.parts.extend_from_slice(&path.parts[index + 1..]);
        return resolve(rest, links - 1);
    }
    Ok(current)
}

pub(crate) fn failure(error: &std::io::Error) -> PlatformError {
    read_error(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(path: &str) -> PlatformError {
        parse(Path::new(path)).unwrap_err()
    }

    #[test]
    fn normaliza_sem_olhar_o_disco() {
        let path = parse(Path::new(r"c:/Users\ana\.\docs\..\fotos\")).unwrap();
        assert_eq!(path.drive, 'C');
        assert_eq!(path.parts, ["Users", "ana", "fotos"]);
        assert!(parse(Path::new(r"C:\..\..\")).unwrap().parts.is_empty());
    }

    #[test]
    fn rede_e_dispositivo_sao_recusados_antes_de_qualquer_acesso() {
        for path in [
            r"\\servidor\pasta",
            r"//servidor/pasta",
            r"\\?\C:\a",
            r"\\.\pipe\x",
            r"\??\UNC\s\p",
            r"C:\pasta\nul",
            r"C:\COM1.txt",
            r"C:\lpt9",
        ] {
            assert_eq!(refused(path), PlatformError::NetworkPath, "{path}");
        }
    }

    #[test]
    fn formas_ambiguas_sao_recusadas() {
        for path in [
            r"pasta\a.txt",
            r"C:a.txt",
            r"\Windows",
            r"C:\a.exe::$DATA",
            r"C:\a.exe.",
            r"C:\a.exe ",
            r"C:\pasta \a.exe",
            "C:\\a\nb",
            r"C:\a*",
            "",
            "é:\\a",
        ] {
            assert_eq!(refused(path), PlatformError::UnsupportedAction, "{path}");
        }
    }

    #[test]
    fn nomes_parecidos_com_dispositivo_passam() {
        for path in [r"C:\console", r"C:\com10", r"C:\nullo.txt", r"C:\comum"] {
            assert!(parse(Path::new(path)).is_ok(), "{path}");
        }
    }

    #[test]
    fn letra_de_unidade_de_rede_e_reconhecida_pelo_dispositivo() {
        assert!(is_network_device(r"\Device\LanmanRedirector\;Z:0\srv\p"));
        assert!(is_network_device(r"\??\UNC\srv\p"));
        assert!(is_network_device(r"\Device\Mup\srv\p"));
        assert!(!is_network_device(r"\Device\HarddiskVolume3"));
        assert!(!is_network_device(r"\??\C:\pasta"));
    }

    #[test]
    fn caminho_local_existente_e_resolvido() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a b.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(local(&file).unwrap().is_file());
        let missing = local(&folder.path().join("nada"));
        assert_eq!(missing, Err(PlatformError::PathNotFound));
    }

    #[test]
    fn unidade_inexistente_nao_e_encontrada() {
        let free = ('A'..='Z')
            .rev()
            .find(|letter| device_of(*letter).is_none());
        if let Some(letter) = free {
            let path = PathBuf::from(format!("{letter}:\\x"));
            assert_eq!(local(&path), Err(PlatformError::PathNotFound));
        }
    }

    #[test]
    fn caminho_exato_nao_completa_extensao_nem_reinterpreta_o_fim() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("mal.exe");
        std::fs::write(&program, "").unwrap();
        let base = folder.path().to_str().unwrap();
        // Só existe `mal.exe`: `mal` não pode virar ele.
        let missing = exact(&folder.path().join("mal"));
        assert_eq!(missing, Err(PlatformError::PathNotFound));
        for end in [
            r"mal.exe\",
            "mal.exe/",
            r"mal.exe\.",
            r"mal.exe\\",
            r"mal.exe\x\..",
            "mal.exe.",
            "mal.exe ",
            r".\mal.exe",
            "mal.exe::$DATA",
        ] {
            let error = exact(Path::new(&format!(r"{base}\{end}"))).unwrap_err();
            assert_eq!(error, PlatformError::UnsupportedAction, "{end}");
            assert!(error.is_before_dispatch());
        }
        assert!(exact(&program).unwrap().ends_with("mal.exe"));
        // Com os dois presentes, vale o que foi pedido.
        let plain = folder.path().join("mal");
        std::fs::write(&plain, "").unwrap();
        assert!(exact(&plain).unwrap().ends_with("mal"));
        // Pasta pode terminar com barra.
        assert!(exact(Path::new(&format!(r"{base}\"))).unwrap().is_dir());
    }

    #[test]
    fn nome_curto_nao_esconde_a_extensao() {
        let folder = tempfile::tempdir().unwrap();
        let long = folder.path().join("arquivo comprido.settingcontent-ms");
        std::fs::write(&long, "").unwrap();
        assert!(exact(&long).is_ok());
        // Nem todo disco cria nomes curtos.
        let short = folder.path().join("ARQUIV~1.SET");
        if short.exists() {
            assert_eq!(exact(&short), Err(PlatformError::UnsupportedAction));
        }
    }

    /// Cria uma junção, que não exige administrador como um atalho simbólico.
    /// `target` é gravado como está, sem o Windows conferir se existe.
    fn junction(link: &Path, target: &str) {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;

        const MOUNT_POINT: u32 = 0xA000_0003;
        const SET_REPARSE_POINT: u32 = 0x0009_00A4;
        const OPEN_LINK_ITSELF: u32 = 0x0220_0000;
        windows::core::link!("kernel32.dll" "system" fn DeviceIoControl(
            file: *mut std::ffi::c_void, code: u32, input: *const u8, input_size: u32,
            output: *mut u8, output_size: u32, returned: *mut u32, overlapped: *mut u8) -> i32);

        std::fs::create_dir(link).unwrap();
        let name: Vec<u8> = format!(r"\??\{target}")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let size = u16::try_from(name.len()).unwrap();
        let mut data = MOUNT_POINT.to_le_bytes().to_vec();
        // Tamanho do resto, reservado, e posição e tamanho dos dois nomes.
        for field in [size + 12, 0, 0, size, size + 2, 0] {
            data.extend(field.to_le_bytes());
        }
        data.extend(&name);
        data.extend([0; 4]);
        let folder = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(OPEN_LINK_ITSELF)
            .open(link)
            .unwrap();
        let mut returned = 0;
        // SAFETY: `data` descreve uma junção completa e vive durante a chamada; não há
        // saída nem operação assíncrona.
        let done = unsafe {
            DeviceIoControl(
                folder.as_raw_handle(),
                SET_REPARSE_POINT,
                data.as_ptr(),
                u32::try_from(data.len()).unwrap(),
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(done, 0, "{}", std::io::Error::last_os_error());
    }

    #[test]
    fn juncao_local_e_seguida_ate_o_destino() {
        let folder = tempfile::tempdir().unwrap();
        let real = folder.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("a.txt"), "x").unwrap();
        let link = folder.path().join("atalho");
        junction(&link, real.to_str().unwrap());
        let resolved = local(&link.join("a.txt")).unwrap();
        assert!(resolved.ends_with(r"real\a.txt"));
    }

    #[test]
    fn juncao_para_a_rede_e_recusada_sem_ser_seguida() {
        let folder = tempfile::tempdir().unwrap();
        let link = folder.path().join("atalho");
        junction(&link, r"UNC\servidor-inexistente\pasta");
        let result = local(&link.join("a.txt"));
        assert_eq!(result, Err(PlatformError::NetworkPath));
    }

    #[test]
    fn juncao_em_circulo_nao_trava() {
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = (folder.path().join("a"), folder.path().join("b"));
        junction(&a, b.to_str().unwrap());
        junction(&b, a.to_str().unwrap());
        assert!(local(&a.join("x")).is_err());
    }
}
