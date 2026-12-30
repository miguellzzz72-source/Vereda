//! Usar um serviço com chave própria, em vez da assinatura de uma CLI.
//!
//! A chave passa uma vez da janela para cá e vai direto para o cofre do sistema. Não volta
//! para a interface, não entra na configuração e não aparece em nenhum registro.

use std::sync::Arc;

use tauri::{AppHandle, State};
use vereda_config::{ApiBaseUrl, ProviderSettings};
use vereda_domain::{ModelId, ProviderKind, SecretId, SecretStore, SecretStoreError, SecretString};
use vereda_providers::{ProviderRegistry, ProviderSpec};

use crate::commands;
use crate::engine::{Engine, lock, secrets};

/// Só a chave do serviço em uso é guardada, sempre neste lugar.
const PLACE: &str = "provider.api_key";
const LONGEST_KEY: usize = 4_096;

/// De onde vem a chave do serviço pedido.
enum Key {
    New(SecretString),
    /// A que já está no cofre.
    Same,
    /// Um servidor deste computador pode não pedir chave.
    None,
}

/// Uma chave guardada só serve para o endereço para o qual foi dada: aproveitá-la em outro
/// a entregaria a quem a pessoa não escolheu.
fn key_for(typed: String, before: &ProviderSettings, wanted: &ProviderSettings) -> Option<Key> {
    let typed = SecretString::new(typed);
    if !typed.expose().trim().is_empty() {
        return Some(Key::New(SecretString::new(typed.expose().trim())));
    }
    let same_place = before.kind == wanted.kind && before.base_url == wanted.base_url;
    if same_place && before.api_key_ref.is_some() {
        return Some(Key::Same);
    }
    let here = wanted.base_url.as_ref();
    here.is_some_and(|base| base.url().is_loopback())
        .then_some(Key::None)
}

/// Um cofre com uma chave só, para conferi-la antes de guardar.
struct InHand(SecretString);

impl SecretStore for InHand {
    fn get(&self, _: &SecretId) -> Result<Option<SecretString>, SecretStoreError> {
        Ok(Some(self.0.clone()))
    }

    fn set(&self, _: &SecretId, _: SecretString) -> Result<(), SecretStoreError> {
        Err(SecretStoreError::AccessDenied)
    }

    fn delete(&self, _: &SecretId) -> Result<(), SecretStoreError> {
        Err(SecretStoreError::AccessDenied)
    }
}

/// Pergunta ao serviço se ele aceita a chave. Não gasta cota do modelo.
async fn check(settings: &ProviderSettings, vault: Arc<dyn SecretStore>) -> Result<(), String> {
    let spec = ProviderSpec::from_settings(settings).ok_or("escolha um serviço")?;
    let adapter = ProviderRegistry::standard(vault).build(&spec);
    let adapter = adapter.map_err(|e| e.to_string())?;
    let ready = adapter.readiness().await;
    adapter.shutdown().await;
    ready.map_err(|e| e.to_string())
}

/// Confere, guarda a chave e passa a usar o serviço. Se algo falha, nada muda.
#[tauri::command]
pub async fn use_own_key(
    app: AppHandle,
    engine: State<'_, Engine>,
    kind: ProviderKind,
    model: String,
    address: Option<String>,
    key: String,
) -> Result<(), String> {
    if !kind.uses_api_key() {
        return Err("este serviço não usa chave".into());
    }
    if key.len() > LONGEST_KEY {
        return Err("isso é grande demais para ser uma chave".into());
    }
    let address = address.map(|text| text.trim().to_owned());
    let address = address.filter(|text| !text.is_empty());
    let base_url = address.map(|text| ApiBaseUrl::parse(&text)).transpose();
    let mut config = lock(&engine.shared.config).clone();
    let mut wanted = ProviderSettings {
        kind: Some(kind),
        model: Some(ModelId::new(model.trim()).map_err(|e| e.to_string())?),
        effort: None,
        base_url: base_url.map_err(|e| e.to_string())?,
        api_key_ref: None,
    };
    let key = key_for(key, &config.provider, &wanted).ok_or("cole a chave do serviço")?;
    if !matches!(key, Key::None) {
        wanted.api_key_ref = Some(SecretId::new(PLACE).map_err(|e| e.to_string())?);
    }
    let vault = secrets();
    if let Key::New(key) = &key {
        check(&wanted, Arc::new(InHand(key.clone()))).await?;
    } else {
        check(&wanted, Arc::clone(&vault)).await?;
    }
    let place = wanted.api_key_ref.clone();
    config.provider = wanted;
    if let (Key::New(key), Some(place)) = (key, place) {
        let before = vault.get(&place).map_err(|e| e.to_string())?;
        vault.set(&place, key).map_err(|e| e.to_string())?;
        if let Err(error) = commands::apply(&app, &engine, config) {
            // Sem isto, a configuração antiga mandaria a chave nova ao serviço antigo.
            let _ = match before {
                Some(before) => vault.set(&place, before),
                None => vault.delete(&place),
            };
            return Err(error);
        }
    } else {
        commands::apply(&app, &engine, config)?;
    }
    // Com a mesma configuração e outra chave, a conexão aberta ainda usaria a antiga.
    engine.reload();
    Ok(())
}

/// Tira do cofre a chave que deixou de ser usada. Uma que a pessoa guardou por conta
/// própria, com outro nome, não é nossa para apagar.
pub fn forget_unused(before: &ProviderSettings, now: &ProviderSettings) -> Result<(), String> {
    match (&before.api_key_ref, &now.api_key_ref) {
        (Some(place), None) if place.as_str() == PLACE => {
            secrets().delete(place).map_err(|e| e.to_string())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(kind: ProviderKind, address: Option<&str>, saved: bool) -> ProviderSettings {
        ProviderSettings {
            kind: Some(kind),
            model: None,
            effort: None,
            base_url: address.map(|text| ApiBaseUrl::parse(text).unwrap()),
            api_key_ref: saved.then(|| SecretId::new(PLACE).unwrap()),
        }
    }

    #[test]
    fn a_chave_guardada_nunca_vai_para_outro_endereco() {
        use ProviderKind::{Anthropic, OpenAiCompatible as Other};
        let before = settings(Other, Some("https://a.example/v1"), true);
        let same = settings(Other, Some("https://a.example/v1"), false);
        assert!(matches!(
            key_for(" ".into(), &before, &same),
            Some(Key::Same)
        ));
        for elsewhere in [
            settings(Other, Some("https://b.example/v1"), false),
            settings(Anthropic, Some("https://a.example/v1"), false),
            settings(Anthropic, None, false),
        ] {
            assert!(key_for(String::new(), &before, &elsewhere).is_none());
        }
    }

    #[test]
    fn so_um_servidor_deste_computador_dispensa_chave() {
        let before = settings(ProviderKind::ClaudeCode, None, false);
        let local = settings(
            ProviderKind::OpenAiCompatible,
            Some("http://127.0.0.1:11434/v1"),
            false,
        );
        assert!(matches!(
            key_for(String::new(), &before, &local),
            Some(Key::None)
        ));
        assert!(matches!(
            key_for(" abc \n".into(), &before, &local),
            Some(Key::New(key)) if key.expose() == "abc"
        ));
    }
}
