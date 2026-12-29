//! De quem é uma janela e com que privilégio ele roda.

use std::sync::OnceLock;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::core::{Owned, PWSTR};

fn open(process_id: u32) -> Option<Owned<HANDLE>> {
    // SAFETY: pede só leitura limitada; o handle devolvido é nosso e `Owned` o fecha.
    unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id)
            .ok()
            .map(|handle| Owned::new(handle))
    }
}

/// Nome do executável, como `notepad.exe`. Vazio se não der para saber.
pub(crate) fn name(process_id: u32) -> String {
    if process_id == 0 {
        return String::new();
    }
    from_image(process_id)
        .or_else(|| from_snapshot(process_id))
        .unwrap_or_default()
}

/// Funciona também com processos elevados: o direito limitado basta.
fn from_image(process_id: u32) -> Option<String> {
    let process = open(process_id)?;
    let mut buffer = vec![0u16; 32_768];
    let mut length = u32::try_from(buffer.len()).ok()?;
    // SAFETY: o ponteiro e o tamanho descrevem `buffer`, que vive até o fim da função.
    unsafe {
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    let path = String::from_utf16_lossy(buffer.get(..length as usize)?);
    file_name(&path)
}

/// Para processos que nem a leitura limitada abre, como os de outros usuários.
fn from_snapshot(process_id: u32) -> Option<String> {
    // SAFETY: cria um retrato só de leitura; `Owned` fecha o handle.
    let snapshot = unsafe { Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?) };
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `entry` é válido e tem `dwSize` preenchido, como a função exige.
    let mut found = unsafe { Process32FirstW(*snapshot, &mut entry) };
    while found.is_ok() {
        if entry.th32ProcessID == process_id {
            let end = entry.szExeFile.iter().position(|c| *c == 0)?;
            return file_name(&String::from_utf16_lossy(&entry.szExeFile[..end]));
        }
        // SAFETY: igual à chamada acima.
        found = unsafe { Process32NextW(*snapshot, &mut entry) };
    }
    None
}

fn file_name(path: &str) -> Option<String> {
    let name = path.rsplit('\\').next().unwrap_or(path).trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Identificador de app da loja, como `Microsoft.WindowsCalculator_...!App`.
pub(crate) fn app_model_id(process_id: u32) -> Option<String> {
    let process = open(process_id)?;
    let mut buffer = [0u16; 512];
    let mut length = 512u32;
    // SAFETY: o ponteiro e o tamanho descrevem `buffer`.
    let status = unsafe {
        GetApplicationUserModelId(*process, &mut length, Some(PWSTR(buffer.as_mut_ptr())))
    };
    if status.is_err() {
        return None;
    }
    // O tamanho devolvido inclui o zero final.
    let end = usize::try_from(length).ok()?.checked_sub(1)?;
    buffer.get(..end).map(String::from_utf16_lossy)
}

/// Nível de integridade do processo: o Windows só deixa enviar teclas e cliques a
/// quem tem nível igual ou menor.
fn integrity(process_id: u32) -> Option<u32> {
    let process = open(process_id)?;
    let mut token = HANDLE::default();
    // SAFETY: `token` recebe um handle nosso, fechado por `Owned`.
    let token = unsafe {
        OpenProcessToken(*process, TOKEN_QUERY, &mut token).ok()?;
        Owned::new(token)
    };
    // `u64` garante o alinhamento de `TOKEN_MANDATORY_LABEL`.
    let mut buffer = [0u64; 32];
    let mut used = 0u32;
    // SAFETY: o tamanho informado é o de `buffer`. Em caso de sucesso, ele contém um
    // `TOKEN_MANDATORY_LABEL` cujo SID aponta para dentro do próprio buffer.
    unsafe {
        GetTokenInformation(
            *token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            u32::try_from(size_of_val(&buffer)).ok()?,
            &mut used,
        )
        .ok()?;
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let last = u32::from(*GetSidSubAuthorityCount(label.Label.Sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(label.Label.Sid, last))
    }
}

/// `true` se o Windows descartaria em silêncio o que mandássemos a este processo.
pub(crate) fn outranks_us(process_id: u32) -> bool {
    static OURS: OnceLock<Option<u32>> = OnceLock::new();
    let ours = *OURS.get_or_init(|| integrity(std::process::id()));
    match (ours, integrity(process_id)) {
        (Some(ours), Some(theirs)) => theirs > ours,
        // Não dá para abrir: é de outro usuário ou do sistema.
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_nome_do_proprio_processo_e_o_do_executavel() {
        let expected = std::env::current_exe().unwrap();
        let expected = expected.file_name().unwrap().to_string_lossy();
        assert_eq!(name(std::process::id()), expected);
        assert_eq!(
            from_snapshot(std::process::id()).as_deref(),
            Some(&*expected)
        );
    }

    #[test]
    fn processo_inexistente_nao_tem_nome() {
        assert_eq!(name(0), "");
        assert_eq!(name(u32::MAX - 3), "");
    }

    #[test]
    fn nosso_processo_nao_esta_acima_de_nos() {
        assert!(integrity(std::process::id()).is_some());
        assert!(!outranks_us(std::process::id()));
    }

    #[test]
    fn processo_que_nao_abre_conta_como_acima() {
        assert!(outranks_us(u32::MAX - 3));
    }

    #[test]
    fn app_comum_nao_tem_identificador_da_loja() {
        assert_eq!(app_model_id(std::process::id()), None);
    }
}
