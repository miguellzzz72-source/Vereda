//! Leitura de textos do registro. Nada aqui grava.

use windows::Win32::System::Registry::{HKEY, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::HSTRING;

/// O texto de um valor, com variáveis como `%SystemRoot%` já trocadas.
///
/// `value` vazio lê o valor padrão da chave.
pub(crate) fn text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let mut buffer = vec![0u16; 4096];
    let mut size = u32::try_from(buffer.len() * 2).ok()?;
    // SAFETY: ponteiro e tamanho em bytes descrevem `buffer`; os nomes terminam em
    // zero. O sistema garante o zero final no texto que devolve.
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let end = buffer.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

    #[test]
    fn le_um_valor_conhecido_e_ignora_o_que_nao_existe() {
        let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let root = text(HKEY_LOCAL_MACHINE, key, "SystemRoot").unwrap();
        assert!(std::path::Path::new(&root).is_dir());
        assert_eq!(text(HKEY_LOCAL_MACHINE, key, "NaoExiste"), None);
        assert_eq!(text(HKEY_LOCAL_MACHINE, r"SOFTWARE\NaoExiste", ""), None);
    }
}
