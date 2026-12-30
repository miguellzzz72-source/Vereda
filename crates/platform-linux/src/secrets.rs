//! Segredos no cofre da área de trabalho (GNOME Keyring, KWallet, KeePassXC), pelo Secret
//! Service.

use std::collections::HashMap;

use vereda_domain::{SecretId, SecretStore, SecretStoreError, SecretString};
use zbus::blocking::Connection;
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Type, Value};

const BUS: &str = "org.freedesktop.secrets";
const SERVICE: (&str, &str) = ("/org/freedesktop/secrets", "org.freedesktop.Secret.Service");
const DEFAULT: (&str, &str) = (
    "/org/freedesktop/secrets/aliases/default",
    "org.freedesktop.Secret.Collection",
);
const ITEM: &str = "org.freedesktop.Secret.Item";
/// O caminho que quer dizer "nada".
const NOTHING: &str = "/";

/// Sessão, parâmetros, valor e tipo, como o serviço os troca.
type Sealed = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

/// O cofre da pessoa que está usando o computador.
#[derive(Debug, Clone, Copy, Default)]
pub struct SecretService;

fn failure<E>(_: E) -> SecretStoreError {
    SecretStoreError::Unavailable("o Secret Service não respondeu".into())
}

struct Vault {
    bus: Connection,
    session: OwnedObjectPath,
}

impl Vault {
    fn open() -> Result<Self, SecretStoreError> {
        let bus = Connection::session().map_err(failure)?;
        // O barramento da pessoa já é só dela: cifrar aqui não protegeria de mais ninguém.
        let plain = ("plain", Value::from(""));
        let reply: (OwnedValue, OwnedObjectPath) = call(&bus, SERVICE, "OpenSession", &plain)?;
        Ok(Self {
            bus,
            session: reply.1,
        })
    }

    /// Os itens com este nome. Pede para abrir o cofre só se não precisar de senha.
    fn find(&self, id: &SecretId) -> Result<Vec<OwnedObjectPath>, SecretStoreError> {
        let wanted = attributes(id);
        let found: (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
            call(&self.bus, SERVICE, "SearchItems", &(wanted,))?;
        let (mut open, locked) = found;
        if !locked.is_empty() {
            open.extend(self.unlock(&locked)?);
        }
        Ok(open)
    }

    fn unlock(&self, what: &[OwnedObjectPath]) -> Result<Vec<OwnedObjectPath>, SecretStoreError> {
        let reply: (Vec<OwnedObjectPath>, OwnedObjectPath) =
            call(&self.bus, SERVICE, "Unlock", &(what,))?;
        // Um pedido de senha na tela não tem quem o responda aqui.
        (reply.1.as_str() == NOTHING)
            .then_some(reply.0)
            .ok_or(SecretStoreError::AccessDenied)
    }
}

fn call<B, T>(
    bus: &Connection,
    (path, interface): (&str, &str),
    method: &str,
    body: &B,
) -> Result<T, SecretStoreError>
where
    B: serde::Serialize + DynamicType,
    T: serde::de::DeserializeOwned + Type,
{
    let reply = bus.call_method(Some(BUS), path, Some(interface), method, body);
    let reply = reply.map_err(failure)?;
    reply.body().deserialize().map_err(failure)
}

fn attributes(id: &SecretId) -> HashMap<&str, &str> {
    HashMap::from([("application", "vereda"), ("name", id.as_str())])
}

impl SecretStore for SecretService {
    fn get(&self, id: &SecretId) -> Result<Option<SecretString>, SecretStoreError> {
        let vault = Vault::open()?;
        let Some(item) = vault.find(id)?.into_iter().next() else {
            return Ok(None);
        };
        let place = (item.as_str(), ITEM);
        let sealed: (Sealed,) = call(&vault.bus, place, "GetSecret", &(&vault.session,))?;
        let text = String::from_utf8(sealed.0.2).map_err(failure)?;
        Ok(Some(SecretString::new(text)))
    }

    fn set(&self, id: &SecretId, value: SecretString) -> Result<(), SecretStoreError> {
        let vault = Vault::open()?;
        let collection = OwnedObjectPath::try_from(DEFAULT.0).map_err(failure)?;
        vault.unlock(&[collection])?;
        let properties: HashMap<&str, Value<'_>> = HashMap::from([
            (
                "org.freedesktop.Secret.Item.Label",
                Value::from(format!("Vereda: {}", id.as_str())),
            ),
            (
                "org.freedesktop.Secret.Item.Attributes",
                Value::from(attributes(id)),
            ),
        ]);
        let secret = (
            &vault.session,
            Vec::<u8>::new(),
            value.expose().as_bytes(),
            "text/plain; charset=utf8",
        );
        let body = (properties, secret, true);
        let made: (OwnedObjectPath, OwnedObjectPath) =
            call(&vault.bus, DEFAULT, "CreateItem", &body)?;
        (made.1.as_str() == NOTHING)
            .then_some(())
            .ok_or(SecretStoreError::AccessDenied)
    }

    fn delete(&self, id: &SecretId) -> Result<(), SecretStoreError> {
        let vault = Vault::open()?;
        for item in vault.find(id)? {
            let place = (item.as_str(), ITEM);
            let prompt: OwnedObjectPath = call(&vault.bus, place, "Delete", &())?;
            if prompt.as_str() != NOTHING {
                return Err(SecretStoreError::AccessDenied);
            }
        }
        Ok(())
    }
}
