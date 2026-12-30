//! Em que tipo de disco um caminho está, lido de `/proc/self/mountinfo`. Só dados.

use std::path::{Path, PathBuf};

/// Discos que ficam em outra máquina.
const NETWORK: &[&str] = &[
    "9p",
    "afs",
    "ceph",
    "cifs",
    "coda",
    "davfs",
    "fuse.davfs2",
    "fuse.glusterfs",
    "fuse.gvfsd-fuse",
    "fuse.rclone",
    "fuse.s3fs",
    "fuse.sshfs",
    "ncpfs",
    "nfs",
    "nfs4",
    "smb3",
    "smbfs",
];

/// Espaço e outros caracteres vêm como `\040`.
fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let digits = bytes.get(index + 1..index + 4);
        let octal = digits
            .filter(|digits| {
                bytes[index] == b'\\' && digits.iter().all(|d| (b'0'..=b'7').contains(d))
            })
            .map(|digits| {
                digits
                    .iter()
                    .fold(0u32, |sum, d| sum * 8 + u32::from(d - b'0'))
            });
        match octal.and_then(|code| u8::try_from(code).ok()) {
            Some(byte) => {
                out.push(byte);
                index += 4;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mount(line: &str) -> Option<(PathBuf, &str)> {
    let place = line.split(' ').nth(4)?;
    // O número de campos opcionais varia; um traço marca o fim deles.
    let (_, rest) = line.split_once(" - ")?;
    Some((PathBuf::from(unescape(place)), rest.split(' ').next()?))
}

/// `true` se o caminho, já sem atalhos, está num disco de rede. Na dúvida, também.
pub(crate) fn is_remote(mountinfo: &str, path: &Path) -> bool {
    let mounts = mountinfo.lines().filter_map(mount);
    let holding = mounts.filter(|(place, _)| path.starts_with(place));
    // Montagens empilhadas no mesmo lugar: vale a última.
    let nearest = holding.max_by_key(|(place, _)| place.components().count());
    nearest.is_none_or(|(_, kind)| NETWORK.contains(&kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "\
        22 1 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw\n\
        40 22 0:35 / /mnt/casa\\040nova rw - cifs //servidor/x rw\n\
        41 22 0:36 / /mnt/fotos rw shared:3 master:1 - nfs4 servidor:/f rw\n";

    #[test]
    fn vale_a_montagem_mais_proxima() {
        for (path, remote) in [
            ("/home/ana/a.txt", false),
            ("/mnt/casa nova/a", true),
            ("/mnt/fotos", true),
            ("/mnt/fotos2/a", false),
        ] {
            assert_eq!(is_remote(INFO, Path::new(path)), remote, "{path}");
        }
    }

    #[test]
    fn sem_resposta_conta_como_rede() {
        assert!(is_remote("", Path::new("/a")));
    }
}
