use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;

use super::*;

static NO: AtomicBool = AtomicBool::new(false);

fn digest(bytes: &[u8]) -> String {
    copy(bytes, &mut io::sink(), u64::MAX, |_| Ok(()))
        .unwrap()
        .1
}

fn expected(name: &str, body: &[u8]) -> Expected {
    Expected {
        name: name.into(),
        path: None,
        bytes: body.len() as u64,
        sha256: digest(body),
    }
}

fn package(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let packed = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    let mut tar = tar::Builder::new(packed);
    for (name, body) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(body.len() as u64);
        header.set_mode(0o644);
        // Direto no cabeçalho: a biblioteca recusaria escrever um nome malicioso.
        header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_cksum();
        tar.append(&header, *body).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn store(folder: &Path, url: &str, package: &[u8], files: Vec<Expected>) -> Bundle {
    Bundle {
        folder: folder.join("modelo"),
        manifest: Manifest {
            name: "modelo".into(),
            downloads: vec![Download {
                url: format!("{url}/voz.tar.bz2"),
                bytes: package.len() as u64,
                sha256: digest(package),
                packed: true,
            }],
            files,
        },
    }
}

/// Um servidor que entrega `body` e, na primeira vez, cai no meio.
fn server(body: Vec<u8>, drop_at: Option<usize>) -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let ranges = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = Arc::clone(&ranges);
    std::thread::spawn(move || {
        let mut drop_at = drop_at;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut range = String::new();
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let line = line.unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("range: ") {
                    range = value.to_owned();
                }
                if line.is_empty() {
                    break;
                }
            }
            seen.lock().unwrap().push(range.clone());
            let from = range.trim_start_matches("bytes=").trim_end_matches('-');
            let from: usize = from.parse().unwrap_or(0);
            let status = if from > 0 {
                "206 Partial Content"
            } else {
                "200 OK"
            };
            let rest = &body[from..];
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
                rest.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            let end = drop_at.take().unwrap_or(rest.len());
            stream.write_all(&rest[..end]).unwrap();
        }
    });
    (url, ranges)
}

#[test]
fn baixa_confere_e_instala_so_o_esperado() {
    let folder = tempfile::tempdir().unwrap();
    let packed = package(&[
        ("m/pesos", b"conteudo"),
        ("m/LEIAME", b"nao interessa"),
        ("m/exemplos/pesos", b"outro com o mesmo nome"),
    ]);
    let (url, _) = server(packed.clone(), None);
    let store = store(
        folder.path(),
        &url,
        &packed,
        vec![expected("pesos", b"conteudo")],
    );
    let mut last = None;
    store.install(&NO, |p| last = Some(p)).unwrap();
    assert_eq!(last, Some(Progress::Preparing));
    assert!(store.is_installed());
    assert!(store.verified("pesos").is_ok());
    let left: Vec<_> = fs::read_dir(store.folder()).unwrap().collect();
    assert_eq!(left.len(), 1, "sobrou lixo: {left:?}");
}

#[test]
fn um_download_que_caiu_continua_de_onde_parou() {
    let folder = tempfile::tempdir().unwrap();
    let packed = package(&[("m/pesos", b"conteudo")]);
    let (url, ranges) = server(packed.clone(), Some(20));
    let store = store(
        folder.path(),
        &url,
        &packed,
        vec![expected("pesos", b"conteudo")],
    );
    let first = store.install(&NO, |_| {});
    assert!(
        matches!(first, Err(DownloadError::Interrupted(_))),
        "{first:?}"
    );
    assert!(!store.is_installed());
    store.install(&NO, |_| {}).unwrap();
    assert_eq!(*ranges.lock().unwrap(), ["", "bytes=20-"]);
}

#[test]
fn um_download_adulterado_e_recusado_e_apagado() {
    let folder = tempfile::tempdir().unwrap();
    let packed = package(&[("m/pesos", b"conteudo")]);
    let mut wrong = packed.clone();
    wrong[15] ^= 1;
    let (url, _) = server(wrong, None);
    let store = store(
        folder.path(),
        &url,
        &packed,
        vec![expected("pesos", b"conteudo")],
    );
    let result = store.install(&NO, |_| {});
    assert!(
        matches!(result, Err(DownloadError::Corrupted(_))),
        "{result:?}"
    );
    assert!(!store.folder().join("pesos").exists());
    assert!(!store.folder().join("baixando/voz.tar.bz2").exists());
}

#[test]
fn um_arquivo_trocado_dentro_do_pacote_e_recusado() {
    let folder = tempfile::tempdir().unwrap();
    for body in [&b"CONTEUDO"[..], b"conteudo grande demais", b"curto"] {
        let packed = package(&[("m/pesos", body)]);
        let packages = folder.path().join("pacotes");
        fs::create_dir_all(&packages).unwrap();
        fs::write(packages.join("voz.tar.bz2"), &packed).unwrap();
        let store = store(
            folder.path(),
            "x",
            &packed,
            vec![expected("pesos", b"conteudo")],
        );
        let result = store.install_from(&packages, &NO);
        assert!(
            matches!(result, Err(DownloadError::Corrupted(_))),
            "{result:?}"
        );
        assert_eq!(fs::read_dir(store.folder()).unwrap().count(), 0);
    }
}

#[test]
fn um_pacote_nao_escreve_fora_da_pasta() {
    let folder = tempfile::tempdir().unwrap();
    let packed = package(&[("../pesos", b"conteudo"), ("m/pesos", b"conteudo")]);
    let packages = folder.path().join("pacotes");
    fs::create_dir_all(&packages).unwrap();
    fs::write(packages.join("voz.tar.bz2"), &packed).unwrap();
    let store = store(
        folder.path(),
        "x",
        &packed,
        vec![expected("pesos", b"conteudo")],
    );
    store.install_from(&packages, &NO).unwrap();
    assert!(!folder.path().join("pesos").exists());
    assert!(store.folder().join("pesos").exists());
}

#[test]
fn acha_o_arquivo_numa_subpasta_do_pacote() {
    let folder = tempfile::tempdir().unwrap();
    let packed = package(&[("m/pesos", b"o errado"), ("m/lib/pesos", b"conteudo")]);
    let packages = folder.path().join("pacotes");
    fs::create_dir_all(&packages).unwrap();
    fs::write(packages.join("voz.tar.bz2"), &packed).unwrap();
    let mut file = expected("pesos", b"conteudo");
    file.path = Some("lib/pesos".into());
    let store = store(folder.path(), "x", &packed, vec![file]);
    store.install_from(&packages, &NO).unwrap();
    assert!(store.verified("pesos").is_ok());
}

#[test]
fn cancelar_para_e_nao_instala_nada() {
    let folder = tempfile::tempdir().unwrap();
    let packed = package(&[("m/pesos", b"conteudo")]);
    let (url, _) = server(packed.clone(), None);
    let store = store(
        folder.path(),
        &url,
        &packed,
        vec![expected("pesos", b"conteudo")],
    );
    let result = store.install(&AtomicBool::new(true), |_| {});
    assert!(
        matches!(result, Err(DownloadError::Cancelled)),
        "{result:?}"
    );
    assert!(!store.is_installed());
}

#[test]
fn um_arquivo_mexido_depois_de_instalado_nao_e_carregado() {
    let folder = tempfile::tempdir().unwrap();
    let store = store(
        folder.path(),
        "x",
        b"",
        vec![expected("pesos", b"conteudo")],
    );
    fs::create_dir_all(store.folder()).unwrap();
    fs::write(store.folder().join("pesos"), b"c0nteudo").unwrap();
    assert!(store.is_installed(), "o tamanho é o mesmo");
    let result = store.verified("pesos");
    assert!(matches!(result, Err(DownloadError::Corrupted(_))));
}
