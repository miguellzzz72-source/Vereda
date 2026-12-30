use std::sync::Mutex;

use super::*;

/// Som de mentira: cada trecho dura `ms` e tem um volume. Depois, silêncio.
struct Tape(std::vec::IntoIter<Vec<f32>>);

fn tape(parts: &[(usize, f32)]) -> Tape {
    let blocks: Vec<_> = parts
        .iter()
        .flat_map(|(ms, level)| std::iter::repeat_n(vec![*level; 160], ms / 10))
        .collect();
    Tape(blocks.into_iter())
}

impl Audio for Tape {
    fn read(&mut self, _: Duration) -> Result<Option<Vec<f32>>, VoiceError> {
        Ok(Some(self.0.next().unwrap_or_else(|| vec![0.001; 160])))
    }
}

/// Responde os textos em ordem e repete o último.
struct Script(Mutex<Vec<&'static str>>);

impl Transcriber for Script {
    fn transcribe(&self, _: &[f32]) -> String {
        let mut texts = self.0.lock().unwrap();
        if texts.len() > 1 {
            texts.remove(0).to_owned()
        } else {
            texts[0].to_owned()
        }
    }
}

fn run(audio: &mut dyn Audio, texts: &[&'static str]) -> (Result<Ending, VoiceError>, Vec<Heard>) {
    let script = Arc::new(Script(Mutex::new(texts.to_vec())));
    let mut events = Vec::new();
    let result = listen(
        Listening {
            audio,
            is_speech: &mut |w| loudness(w) > 0.05,
            transcriber: Box::new(move || Ok(script)),
            is_complete: &|text| text == "Pare.",
            cancel: &AtomicBool::new(false),
        },
        &mut |h| {
            if !matches!(h, Heard::Level(_)) {
                events.push(h);
            }
        },
    );
    (result, events)
}

#[test]
fn uma_frase_vira_texto_quando_a_pessoa_para_de_falar() {
    let (ending, events) = run(&mut tape(&[(500, 0.001), (900, 0.3)]), &["Abre o bloco."]);
    assert_eq!(ending.unwrap(), Ending::Said("Abre o bloco.".into()));
    assert_eq!(events[0], Heard::Speaking);
}

#[test]
fn falar_de_novo_depois_da_pausa_descarta_o_que_se_adiantou() {
    let mut audio = tape(&[(600, 0.3), (500, 0.001), (600, 0.3)]);
    let (ending, _) = run(&mut audio, &["Abre", "Abre o bloco de notas"]);
    assert_eq!(
        ending.unwrap(),
        Ending::Said("Abre o bloco de notas".into())
    );
}

#[test]
fn um_comando_curto_nao_espera_a_pausa_inteira() {
    struct Counting(Tape, usize);
    impl Audio for Counting {
        fn read(&mut self, wait: Duration) -> Result<Option<Vec<f32>>, VoiceError> {
            self.1 += 1;
            // Tempo real, para a resposta chegar antes de o som acabar.
            std::thread::sleep(Duration::from_millis(1));
            self.0.read(wait)
        }
    }
    let mut audio = Counting(tape(&[(400, 0.3)]), 0);
    let (ending, _) = run(&mut audio, &["Pare."]);
    assert_eq!(ending.unwrap(), Ending::Said("Pare.".into()));
    assert!(audio.1 * 10 < 400 + 850, "ouviu {} ms", audio.1 * 10);
}

#[test]
fn sem_fala_a_escuta_termina_e_diz_se_o_microfone_esta_mudo() {
    let (ending, _) = run(&mut tape(&[(9_000, 0.001)]), &["x"]);
    assert_eq!(ending.unwrap(), Ending::Nothing);
    let (ending, _) = run(&mut tape(&[(9_000, 0.0)]), &["x"]);
    assert_eq!(ending.unwrap(), Ending::Mute);
}

#[test]
fn um_barulho_que_nao_e_palavra_nao_vira_pedido() {
    let (ending, _) = run(&mut tape(&[(600, 0.3)]), &[""]);
    assert_eq!(ending.unwrap(), Ending::Nothing);
}

#[test]
fn se_o_modelo_nao_carrega_a_escuta_diz_por_que() {
    let result = listen(
        Listening {
            audio: &mut tape(&[(60_000, 0.3)]),
            is_speech: &mut |_| true,
            transcriber: Box::new(|| Err(VoiceError::Recognizer)),
            is_complete: &|_| false,
            cancel: &AtomicBool::new(false),
        },
        &mut |_| {},
    );
    assert!(matches!(result, Err(VoiceError::Recognizer)));
}

#[test]
fn cancelar_vale_mesmo_com_o_modelo_carregando() {
    let cancel = AtomicBool::new(false);
    let (go, wait) = channel::<()>();
    let result = listen(
        Listening {
            audio: &mut tape(&[(600, 0.3)]),
            is_speech: &mut |w| loudness(w) > 0.05,
            transcriber: Box::new(move || {
                let _ = wait.recv();
                Err(VoiceError::Recognizer)
            }),
            is_complete: &|_| false,
            cancel: &cancel,
        },
        &mut |h| {
            if h == Heard::Speaking {
                cancel.store(true, Ordering::SeqCst);
            }
        },
    );
    drop(go);
    assert_eq!(result.unwrap(), Ending::Cancelled);
}
