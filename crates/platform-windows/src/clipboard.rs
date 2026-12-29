//! Área de transferência: texto e arquivos.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use vereda_platform::{ClipboardContent, PlatformError, TypedText};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::{HSTRING, w};

use crate::failure::{backend, during};
use crate::{bounded, paths};

const LIMIT: Duration = Duration::from_secs(4);
const RETRY: Duration = Duration::from_millis(20);
const ATTEMPTS: u32 = 15;
/// Limite de leitura, para um conteúdo gigante não travar o agente.
const MAX_READ_BYTES: usize = 8 * 1024 * 1024;

/// A simples presença destes formatos pede sigilo.
const SECRET_FORMATS: &[&str] = &[
    "ExcludeClipboardContentFromMonitorProcessing",
    "Clipboard Viewer Ignore",
    "org.nspasteboard.ConcealedType",
];
/// Estes trazem um número: zero proíbe guardar ou sincronizar o conteúdo.
const PERMISSION_FORMATS: &[&str] = &["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"];

/// Zero, ou um valor que não dá para ler, conta como proibido.
fn forbids(value: Option<&[u8]>) -> bool {
    let number = value.and_then(|bytes| bytes.first_chunk::<4>());
    number.is_none_or(|bytes| *bytes == [0; 4])
}

fn decode_text(bytes: &[u8]) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let units = pairs
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0);
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// O Windows usa `\r\n`; sem isso, o Bloco de Notas antigo juntaria as linhas.
fn encode_text(text: &str) -> Result<Vec<u8>, PlatformError> {
    // Um zero no meio cortaria o texto sem ninguém perceber.
    if text.contains('\0') {
        return Err(PlatformError::ControlCharacter);
    }
    let lines = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let units = lines.encode_utf16().chain([0]);
    Ok(units.flat_map(u16::to_le_bytes).collect())
}

/// Cabeçalho `DROPFILES` seguido dos caminhos, com zero duplo no fim.
fn encode_files(paths: &[PathBuf]) -> Vec<u8> {
    const HEADER: u32 = 20;
    let mut bytes = Vec::new();
    bytes.extend(HEADER.to_le_bytes());
    // Posição do ponteiro e "fora da área cliente": sem uso aqui.
    bytes.extend([0; 12]);
    // Os caminhos são UTF-16.
    bytes.extend(1u32.to_le_bytes());
    for path in paths {
        let units = path.as_os_str().encode_wide().chain([0]);
        bytes.extend(units.flat_map(u16::to_le_bytes));
    }
    bytes.extend([0; 2]);
    bytes
}

fn format(name: &str) -> Option<u32> {
    // SAFETY: registra ou acha um nome de formato; não toca no conteúdo.
    let id = unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) };
    (id != 0).then_some(id)
}

fn has(format: u32) -> bool {
    // SAFETY: só consulta.
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// Área de transferência aberta. Fechá-la é obrigatório: enquanto estiver aberta,
/// nenhum outro programa copia nem cola.
struct Open;

impl Open {
    fn new(owner: Option<HWND>) -> Result<Self, PlatformError> {
        for _ in 0..ATTEMPTS {
            // SAFETY: abre em nome da nossa janela, ou de nenhuma para só ler.
            if unsafe { OpenClipboard(owner) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(RETRY);
        }
        Err(backend("a área de transferência está em uso"))
    }

    fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: a área está aberta (`self`). O bloco pertence ao sistema: é só
        // copiado, dentro do tamanho que ele informa, e destravado em seguida.
        unsafe {
            let block = HGLOBAL(GetClipboardData(format).ok()?.0);
            let start = GlobalLock(block).cast::<u8>().cast_const();
            if start.is_null() {
                return None;
            }
            let length = GlobalSize(block).min(MAX_READ_BYTES);
            let copy = std::slice::from_raw_parts(start, length).to_vec();
            let _ = GlobalUnlock(block);
            Some(copy)
        }
    }

    fn put(&self, format: u32, bytes: &[u8]) -> Result<(), PlatformError> {
        let failed = "falha ao gravar na área de transferência";
        // SAFETY: o bloco tem exatamente `bytes.len()` bytes. Depois de aceito, ele
        // passa a ser do sistema; se for recusado, continua nosso e é liberado.
        unsafe {
            let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(during(failed))?;
            let start = GlobalLock(block).cast::<u8>();
            if start.is_null() {
                let _ = GlobalFree(Some(block));
                return Err(backend(failed));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len());
            let _ = GlobalUnlock(block);
            if let Err(error) = SetClipboardData(format, Some(HANDLE(block.0))) {
                let _ = GlobalFree(Some(block));
                return Err(during(failed)(error));
            }
        }
        Ok(())
    }

    fn is_concealed(&self) -> bool {
        let present = |name: &&str| format(name).filter(|id| has(*id));
        SECRET_FORMATS.iter().any(|name| present(name).is_some())
            || PERMISSION_FORMATS
                .iter()
                .filter_map(present)
                .any(|id| forbids(self.bytes(id).as_deref()))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: esta thread abriu a área em `new`.
        let _ = unsafe { CloseClipboard() };
    }
}

pub(crate) fn read() -> Result<ClipboardContent, PlatformError> {
    // Ler pode exigir que o programa que copiou entregue o conteúdo na hora.
    bounded::run(LIMIT, |_| {
        let open = Open::new(None)?;
        if open.is_concealed() {
            return Ok(ClipboardContent::Concealed);
        }
        let text = u32::from(CF_UNICODETEXT.0);
        if has(text) {
            let bytes = open.bytes(text);
            let bytes = bytes.ok_or_else(|| backend("falha ao ler a área de transferência"))?;
            return Ok(ClipboardContent::Text(TypedText::new(decode_text(&bytes))));
        }
        // SAFETY: só consulta.
        if unsafe { CountClipboardFormats() } == 0 {
            return Ok(ClipboardContent::Empty);
        }
        // Dizer "vazia" seria falso: há uma imagem, arquivos ou outra coisa.
        Err(backend("o conteúdo da área de transferência não é texto"))
    })
}

/// Janela invisível, só de mensagens: gravar exige um dono.
struct Owner(HWND);

impl Owner {
    fn new() -> Result<Self, PlatformError> {
        // SAFETY: usa uma classe que o sistema já registra e não passa ponteiros.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        };
        window
            .map(Self)
            .map_err(during("falha ao preparar a área de transferência"))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: a janela foi criada por esta mesma thread.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn replace(contents: Vec<(u32, Vec<u8>)>) -> Result<(), PlatformError> {
    bounded::run(LIMIT, move |ticket| {
        // A ordem de descarte importa: fecha a área antes de destruir o dono.
        let owner = Owner::new()?;
        let open = Open::new(Some(owner.0))?;
        ticket.begin()?;
        // SAFETY: a área está aberta em nome da nossa janela.
        unsafe { EmptyClipboard() }.map_err(during("falha ao limpar a área de transferência"))?;
        let result = contents
            .iter()
            .try_for_each(|(id, bytes)| open.put(*id, bytes));
        drop(open);
        result
    })
}

pub(crate) fn write_text(text: &str) -> Result<(), PlatformError> {
    replace(vec![(u32::from(CF_UNICODETEXT.0), encode_text(text)?)])
}

pub(crate) fn write_files(files: &[PathBuf]) -> Result<(), PlatformError> {
    if files.is_empty() {
        return Err(PlatformError::PathNotFound);
    }
    let resolve = |path: &PathBuf| paths::local(Path::new(path));
    let files = files.iter().map(resolve).collect::<Result<Vec<_>, _>>()?;
    let effect = format("Preferred DropEffect")
        .ok_or_else(|| backend("falha ao preparar a área de transferência"))?;
    replace(vec![
        (u32::from(CF_HDROP.0), encode_files(&files)),
        // Copiar, e nunca mover: colar não pode apagar o original.
        (effect, DROPEFFECT_COPY.0.to_le_bytes().to_vec()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissao_zero_ou_ilegivel_conta_como_sigilo() {
        assert!(forbids(Some(&[0, 0, 0, 0])));
        assert!(forbids(Some(&[1])));
        assert!(forbids(None));
        assert!(!forbids(Some(&[1, 0, 0, 0, 9, 9])));
    }

    #[test]
    fn texto_vai_e_volta_com_quebras_do_windows() {
        let bytes = encode_text("olá 😀\nfim\r\n").unwrap();
        assert_eq!(decode_text(&bytes), "olá 😀\r\nfim\r\n");
        assert_eq!(bytes[bytes.len() - 2..], [0, 0]);
    }

    #[test]
    fn leitura_para_no_zero_e_ignora_byte_solto() {
        assert_eq!(decode_text(&[b'a', 0, 0, 0, b'b', 0]), "a");
        assert_eq!(decode_text(&[b'a', 0, b'b']), "a");
        assert_eq!(decode_text(&[]), "");
    }

    #[test]
    fn zero_no_meio_e_recusado_antes_de_gravar() {
        let error = encode_text("a\0b").unwrap_err();
        assert!(error.is_before_dispatch());
    }

    #[test]
    fn lista_de_arquivos_no_formato_do_explorer() {
        let bytes = encode_files(&[PathBuf::from("C:\\a"), PathBuf::from("C:\\é")]);
        assert_eq!(bytes[..4], 20u32.to_le_bytes());
        assert_eq!(bytes[16..20], 1u32.to_le_bytes());
        let (pairs, _) = bytes[20..].as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|p| u16::from_le_bytes(*p)).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "C:\\a\0C:\\é\0\0");
    }

    #[test]
    fn arquivo_inexistente_ou_de_rede_nao_chega_a_area() {
        let missing = [PathBuf::from("C:\\nao\\existe\\mesmo.txt")];
        assert_eq!(write_files(&missing), Err(PlatformError::PathNotFound));
        let share = [PathBuf::from("\\\\servidor\\pasta\\a.txt")];
        assert_eq!(write_files(&share), Err(PlatformError::NetworkPath));
        assert_eq!(write_files(&[]), Err(PlatformError::PathNotFound));
    }
}
