//! Segredos no Gerenciador de Credenciais do Windows.

use vereda_domain::{SecretId, SecretStore, SecretStoreError, SecretString};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_NOT_FOUND};
use windows::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{Error, HSTRING, PWSTR};
use zeroize::{Zeroize, Zeroizing};

/// Cofre do usuário atual. O Windows cifra os valores com a conta dele, mas
/// qualquer programa que rode nessa conta pode lê-los.
#[derive(Debug, Clone)]
pub struct CredentialStore {
    prefix: String,
}

impl Default for CredentialStore {
    fn default() -> Self {
        Self::with_prefix("Vereda")
    }
}

impl CredentialStore {
    /// Outro `prefix` separa os segredos, como os de teste.
    pub fn with_prefix(prefix: &str) -> Self {
        Self {
            prefix: prefix.to_owned(),
        }
    }

    fn target(&self, id: &SecretId) -> String {
        format!("{}/{}", self.prefix, id.as_str())
    }
}

fn failure(error: &Error) -> SecretStoreError {
    if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
        return SecretStoreError::AccessDenied;
    }
    SecretStoreError::Unavailable(format!("código 0x{:08X}", error.code().0))
}

fn is_missing(error: &Error) -> bool {
    error.code() == ERROR_NOT_FOUND.to_hresult()
}

/// Memória devolvida por `CredReadW`, apagada antes de ser liberada.
struct Found(*mut CREDENTIALW);

impl Found {
    fn blob(&mut self) -> &mut [u8] {
        // SAFETY: `CredReadW` teve sucesso, então o ponteiro é válido e único até
        // `drop`; o segredo tem exatamente `CredentialBlobSize` bytes.
        unsafe {
            let credential = &*self.0;
            if credential.CredentialBlob.is_null() {
                return &mut [];
            }
            std::slice::from_raw_parts_mut(
                credential.CredentialBlob,
                credential.CredentialBlobSize as usize,
            )
        }
    }
}

impl Drop for Found {
    fn drop(&mut self) {
        self.blob().zeroize();
        // SAFETY: o ponteiro veio de `CredReadW` e não é usado depois.
        unsafe { CredFree(self.0.cast_const().cast()) };
    }
}

impl SecretStore for CredentialStore {
    fn get(&self, id: &SecretId) -> Result<Option<SecretString>, SecretStoreError> {
        let target = HSTRING::from(self.target(id));
        let mut found = std::ptr::null_mut();
        // SAFETY: `found` recebe o endereço de uma credencial, liberada por `Found`.
        match unsafe { CredReadW(&target, CRED_TYPE_GENERIC, None, &mut found) } {
            Err(error) if is_missing(&error) => return Ok(None),
            Err(error) => return Err(failure(&error)),
            Ok(()) => {}
        }
        let mut found = Found(found);
        let value = std::str::from_utf8(found.blob())
            .map_err(|_| SecretStoreError::Unavailable("o valor guardado não é texto".into()))?;
        Ok(Some(SecretString::new(value)))
    }

    fn set(&self, id: &SecretId, value: SecretString) -> Result<(), SecretStoreError> {
        // A API pede ponteiros mutáveis; a cópia do segredo se apaga sozinha.
        let mut blob = Zeroizing::new(value.expose().as_bytes().to_vec());
        let size = u32::try_from(blob.len()).unwrap_or(u32::MAX);
        if size > CRED_MAX_CREDENTIAL_BLOB_SIZE {
            return Err(SecretStoreError::Unavailable(
                "o valor é grande demais para o cofre do Windows".into(),
            ));
        }
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let mut target = wide(&self.target(id));
        let mut user = wide("vereda");
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: size,
            CredentialBlob: blob.as_mut_ptr(),
            // Só nesta máquina: não acompanha o usuário pela rede da empresa.
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: todos os ponteiros vêm de listas locais vivas durante a chamada,
        // os textos terminam em zero e o sistema só copia os dados.
        unsafe { CredWriteW(&credential, 0) }.map_err(|e| failure(&e))
    }

    fn delete(&self, id: &SecretId) -> Result<(), SecretStoreError> {
        let target = HSTRING::from(self.target(id));
        // SAFETY: só recebe o nome da credencial.
        match unsafe { CredDeleteW(&target, CRED_TYPE_GENERIC, None) } {
            Err(error) if !is_missing(&error) => Err(failure(&error)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> SecretId {
        SecretId::new(name).unwrap()
    }

    #[test]
    fn segredo_inexistente_nao_e_erro() {
        let store = CredentialStore::with_prefix("Vereda-teste-que-nao-existe");
        assert!(store.get(&id("grupo.nada")).unwrap().is_none());
    }

    #[test]
    fn valor_grande_demais_e_recusado_sem_chamar_o_cofre() {
        let store = CredentialStore::with_prefix("Vereda-teste-que-nao-existe");
        let huge = SecretString::new("x".repeat(3000));
        let error = store.set(&id("grupo.grande"), huge).unwrap_err();
        assert!(!format!("{error:?}").contains("xxx"));
        assert!(store.get(&id("grupo.grande")).unwrap().is_none());
    }

    #[test]
    fn nome_no_cofre_tem_o_prefixo_do_app() {
        let store = CredentialStore::default();
        assert_eq!(store.target(&id("openai.chave")), "Vereda/openai.chave");
    }

    #[test]
    #[ignore = "grava e apaga uma credencial de teste no Gerenciador de Credenciais"]
    fn ida_e_volta_no_gerenciador_de_credenciais() {
        let store = CredentialStore::with_prefix("Vereda-teste");
        let id = id("teste.ida_e_volta");
        let result = store.set(&id, SecretString::new("ção 😀"));
        let read = store.get(&id);
        store.set(&id, SecretString::new("novo")).unwrap();
        let replaced = store.get(&id);
        store.delete(&id).unwrap();
        result.unwrap();
        assert_eq!(read.unwrap().unwrap().expose(), "ção 😀");
        assert_eq!(replaced.unwrap().unwrap().expose(), "novo");
        assert!(store.get(&id).unwrap().is_none());
        store.delete(&id).unwrap();
    }
}
