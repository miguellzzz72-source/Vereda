//! A resposta do GitHub e a lista de somas.

use serde::Deserialize;

use crate::Version;

/// Só os campos usados; o GitHub manda muitos outros.
#[derive(Debug, Deserialize)]
pub(crate) struct Release {
    pub(crate) tag_name: String,
    pub(crate) body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Asset {
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) browser_download_url: String,
    /// `sha256:…`, calculado pelo próprio GitHub. Versões antigas não têm.
    digest: Option<String>,
}

impl Release {
    pub(crate) fn newer_than(&self, current: Version) -> Option<Version> {
        let version = self.tag_name.strip_prefix('v')?.parse().ok()?;
        (!self.draft && !self.prerelease && version > current).then_some(version)
    }

    /// O único arquivo com esse nome, no endereço em que ele deveria estar.
    pub(crate) fn asset(&self, wanted: impl Fn(&str) -> bool, base: &str) -> Option<&Asset> {
        let mut found = self.assets.iter().filter(|asset| wanted(&asset.name));
        let asset = found.next()?;
        let in_place = asset.browser_download_url.strip_prefix(base) == Some(&asset.name);
        (in_place && found.next().is_none()).then_some(asset)
    }
}

impl Asset {
    pub(crate) fn agrees_with(&self, sha256: &str) -> bool {
        self.digest
            .as_ref()
            .is_none_or(|d| d.strip_prefix("sha256:") == Some(sha256))
    }
}

/// A soma de `name`, no formato do programa `sha256sum`.
pub(crate) fn sum_of(listed: &[u8], name: &str) -> Option<String> {
    let text = std::str::from_utf8(listed).ok()?;
    let mut found = text.lines().filter_map(|line| {
        let (sum, file) = line.split_once(' ')?;
        // Um asterisco marca leitura em modo binário.
        let file = file.trim_start_matches([' ', '*']).trim_end();
        (file == name).then(|| sum.to_ascii_lowercase())
    });
    let sum = found.next()?;
    let valid = sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
    // Duas somas para o mesmo arquivo: não dá para saber qual vale.
    (valid && found.next().is_none()).then_some(sum)
}
