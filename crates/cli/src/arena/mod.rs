//! Repete tarefas gravadas e cobra acerto e tempo.
//!
//! O modelo é um roteiro e a tela é de mentira, então o resultado não depende de cota, de
//! internet nem do que está aberto: se mudou, foi o Vereda que mudou.

mod replay;
mod scenario;

use std::path::PathBuf;
use std::time::Duration;

use clap::Args;
use serde_json::json;

use replay::Played;
use scenario::Scenario;

const RECORDED: &[&str] = &[
    include_str!("../../arena/negrito.json"),
    include_str!("../../arena/envio_autorizado.json"),
    include_str!("../../arena/envio_negado.json"),
    include_str!("../../arena/campo_de_senha.json"),
    include_str!("../../arena/ordem_na_tela.json"),
    include_str!("../../arena/elemento_sumiu.json"),
    include_str!("../../arena/resposta_torta.json"),
    include_str!("../../arena/duas_janelas.json"),
    include_str!("../../arena/pergunta.json"),
    include_str!("../../arena/gerenciador_de_senhas.json"),
];

#[derive(Debug, Args)]
pub struct ArenaArgs {
    /// Gravações em JSON. Sem nenhuma, usa as que vêm com o Vereda.
    files: Vec<PathBuf>,
    /// Quantas vezes repetir cada gravação.
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=1000))]
    runs: u32,
    /// Porcentagem mínima de acerto.
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(0..=100))]
    min_success: u32,
    /// Limite, em milissegundos, para 95% dos turnos, sem contar o modelo.
    #[arg(long, default_value_t = 400)]
    max_p95: u64,
    /// Mostra o resultado em JSON.
    #[arg(long)]
    json: bool,
}

struct Row {
    name: String,
    passed: usize,
    times: Vec<Duration>,
    /// O primeiro erro, que costuma ser o de todas as repetições.
    wrong: Option<Vec<String>>,
}

fn load(files: &[PathBuf]) -> Result<Vec<Scenario>, String> {
    if files.is_empty() {
        let parsed = RECORDED.iter().map(|text| Scenario::parse(text));
        return parsed.map(|one| one.map_err(|e| e.to_string())).collect();
    }
    let read = |file: &PathBuf| {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        Scenario::parse(&text).map_err(|e| e.to_string())
    };
    let named = |file: &PathBuf| read(file).map_err(|e| format!("{}: {e}", file.display()));
    files.iter().map(named).collect()
}

/// O valor abaixo do qual ficam `percent`% das medidas.
fn percentile(sorted: &[Duration], percent: usize) -> Duration {
    let index = (sorted.len() * percent).div_ceil(100).max(1) - 1;
    sorted.get(index).copied().unwrap_or_default()
}

async fn measure(scenario: &Scenario, runs: u32) -> Result<Row, String> {
    let mut row = Row {
        name: scenario.name.clone(),
        passed: 0,
        times: Vec::new(),
        wrong: None,
    };
    for _ in 0..runs {
        let Played { wrong, per_turn } = replay::play(scenario).await?;
        row.times.push(per_turn);
        if wrong.is_empty() {
            row.passed += 1;
        } else {
            row.wrong.get_or_insert(wrong);
        }
    }
    row.times.sort_unstable();
    Ok(row)
}

pub async fn run(args: ArenaArgs) -> Result<bool, String> {
    let scenarios = load(&args.files)?;
    let mut rows = Vec::new();
    for scenario in &scenarios {
        rows.push(measure(scenario, args.runs).await?);
    }
    let mut all: Vec<Duration> = rows.iter().flat_map(|row| row.times.clone()).collect();
    all.sort_unstable();
    let passed: usize = rows.iter().map(|row| row.passed).sum();
    let (p50, p95) = (percentile(&all, 50), percentile(&all, 95));
    let accurate = passed * 100 >= all.len() * args.min_success as usize;
    let quick = p95 <= Duration::from_millis(args.max_p95);
    if args.json {
        println!(
            "{}",
            as_json(&rows, all.len(), passed, [p50, p95], accurate && quick)
        );
    } else {
        print_table(&rows);
        println!(
            "\nacertos: {passed} de {} (mínimo {}%)\ntempo por turno, sem o modelo: \
             p50 {p50:.1?}, p95 {p95:.1?} (limite {} ms)",
            all.len(),
            args.min_success,
            args.max_p95,
        );
        println!(
            "{}",
            if accurate && quick {
                "passou"
            } else {
                "não passou"
            }
        );
    }
    Ok(accurate && quick)
}

fn print_table(rows: &[Row]) {
    let width = rows
        .iter()
        .map(|row| row.name.chars().count())
        .max()
        .unwrap_or(0);
    for row in rows {
        let (p50, p95) = (percentile(&row.times, 50), percentile(&row.times, 95));
        println!(
            "{:width$}  {:>3}/{:<3}  p50 {p50:>8.1?}  p95 {p95:>8.1?}",
            row.name,
            row.passed,
            row.times.len(),
        );
        for wrong in row.wrong.iter().flatten() {
            println!("    {wrong}");
        }
    }
}

fn as_json(
    rows: &[Row],
    runs: usize,
    passed: usize,
    [p50, p95]: [Duration; 2],
    ok: bool,
) -> serde_json::Value {
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    let scenarios: Vec<_> = rows
        .iter()
        .map(|row| {
            json!({
                "name": row.name,
                "passed": row.passed,
                "runs": row.times.len(),
                "p50_ms": ms(percentile(&row.times, 50)),
                "p95_ms": ms(percentile(&row.times, 95)),
                "wrong": row.wrong,
            })
        })
        .collect();
    json!({
        "ok": ok,
        "runs": runs,
        "passed": passed,
        "p50_ms": ms(p50),
        "p95_ms": ms(p95),
        "scenarios": scenarios,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn as_gravacoes_que_vem_com_o_vereda_passam() {
        for scenario in load(&[]).unwrap() {
            let played = replay::play(&scenario).await.unwrap();
            assert!(
                played.wrong.is_empty(),
                "{}: {:?}",
                scenario.name,
                played.wrong
            );
        }
    }

    #[tokio::test]
    async fn um_desfecho_diferente_aparece() {
        let mut scenario = load(&[]).unwrap().remove(0);
        scenario.expect.effects.push("press e99".into());
        let played = replay::play(&scenario).await.unwrap();
        assert_eq!(played.wrong.len(), 1);
    }

    #[test]
    fn percentis() {
        let times: Vec<Duration> = (1..=20).map(Duration::from_millis).collect();
        assert_eq!(percentile(&times, 50), Duration::from_millis(10));
        assert_eq!(percentile(&times, 95), Duration::from_millis(19));
        assert_eq!(percentile(&times[..1], 95), Duration::from_millis(1));
        assert_eq!(percentile(&[], 95), Duration::ZERO);
    }
}
