//! CLI de mentira para os testes: segue o roteiro que estiver ao lado do executável.
//!
//! A cada execução anota os argumentos, o ambiente e o que recebeu, e mantém `alive.N`
//! travado enquanto vive, para que os testes saibam se o processo morreu.

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

use serde_json::{Value, json};

const FOREVER: Duration = Duration::from_secs(3600);

fn append(path: PathBuf, line: &Value) -> io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{line}")
}

fn hold_alive_file(dir: &Path, name: &str) -> io::Result<File> {
    let file = File::create(dir.join(name))?;
    file.lock()?;
    Ok(file)
}

fn print(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

/// Lê linhas até uma conter `text`. `false` no fim da entrada.
fn wait_for(dir: &Path, text: &str) -> io::Result<bool> {
    for line in io::stdin().lock().lines() {
        let line = line?;
        append(dir.join("stdin.jsonl"), &json!(line))?;
        if line.contains(text) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn play(dir: &Path, launch: usize, step: &Value) -> io::Result<Option<ExitCode>> {
    if let Some(text) = step["wait"].as_str() {
        if !wait_for(dir, text)? {
            return Ok(Some(ExitCode::SUCCESS));
        }
    } else if let Some(text) = step["raw"].as_str() {
        print(text)?;
    } else if let Some(size) = step["flood"].as_u64() {
        let block = "x".repeat(64 * 1024);
        for _ in 0..size / 65_536 {
            print(&block)?;
        }
    } else if let Some(name) = step["write"].as_str() {
        // Arquivo que a CLI deixa numa pasta dada por variável de ambiente.
        let base = std::env::var_os(step["under"].as_str().unwrap_or_default());
        let path = PathBuf::from(base.unwrap_or_default()).join(name);
        std::fs::create_dir_all(path.parent().unwrap_or(dir))?;
        std::fs::write(path, step["text"].as_str().unwrap_or_default())?;
    } else if let Some(millis) = step["sleep"].as_u64() {
        std::thread::sleep(Duration::from_millis(millis));
    } else if let Some(code) = step["exit"].as_u64() {
        return Ok(Some(ExitCode::from(u8::try_from(code).unwrap_or(1))));
    } else if step["grandchild"].as_bool() == Some(true) {
        let name = format!("alive.{launch}.child");
        Command::new(std::env::current_exe()?)
            .args(["--grandchild", &name])
            .spawn()?;
        while !dir.join(&name).exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
    } else if step["deaf"].as_bool() == Some(true) {
        std::thread::sleep(FOREVER);
    } else {
        print(&format!("{}\n", step["emit"]))?;
    }
    Ok(None)
}

fn main() -> io::Result<ExitCode> {
    let dir = std::env::current_exe()?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| io::Error::other("executável sem pasta"))?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, name] = &args[..]
        && flag == "--grandchild"
    {
        let _alive = hold_alive_file(&dir, name)?;
        std::thread::sleep(FOREVER);
        return Ok(ExitCode::SUCCESS);
    }
    if args.first().is_some_and(|arg| arg == "debug") {
        print(&std::fs::read_to_string(dir.join("catalog.json"))?)?;
        return Ok(ExitCode::SUCCESS);
    }

    let log = dir.join("launches.jsonl");
    let launch = std::fs::read_to_string(&log).map_or(0, |text| text.lines().count());
    let _alive = hold_alive_file(&dir, &format!("alive.{launch}"))?;
    let env: serde_json::Map<String, Value> = std::env::vars()
        .map(|(name, value)| (name, value.into()))
        .collect();
    let cwd = std::env::current_dir()?;
    let files = std::fs::read_dir(&cwd)?.count();
    append(
        log,
        &json!({"args": args, "env": env, "cwd": cwd, "files_in_cwd": files}),
    )?;

    let numbered = dir.join(format!("script.{launch}.jsonl"));
    let script = if numbered.exists() {
        numbered
    } else {
        dir.join("script.jsonl")
    };
    for line in std::fs::read_to_string(script)?.lines() {
        let step: Value = serde_json::from_str(line)?;
        if let Some(code) = play(&dir, launch, &step)? {
            return Ok(code);
        }
    }
    wait_for(&dir, "\0nunca")?;
    Ok(ExitCode::SUCCESS)
}
