//! Onde uma fala começa e termina. Só contas: sem relógio, sem áudio e sem modelo.

use crate::WINDOW;

const fn windows(ms: usize) -> usize {
    (ms * 16).div_ceil(WINDOW)
}

/// Som mais curto que isto é um clique ou uma tosse.
const START: usize = windows(96);
/// Pausa que já permite adiantar a transcrição.
const PAUSE: usize = windows(320);
/// Pausa que encerra a fala.
const END: usize = windows(850);
/// Sem ninguém falar por este tempo, desiste.
const PATIENCE: usize = windows(8_000);
/// Fala mais longa que isto é cortada.
const LONGEST: usize = windows(60_000);
/// De quanto em quanto tempo mostrar o que já se entendeu.
const PREVIEW: usize = windows(1_300);
/// Depois disto, refazer a prévia inteira pesaria demais.
const PREVIEW_UNTIL: usize = windows(12_000);
/// Quanto guardar de antes da fala, para não comer a primeira sílaba.
const LEAD: usize = windows(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Nothing,
    /// A pessoa começou a falar.
    Started,
    /// Bom momento para mostrar o que já se entendeu.
    Preview,
    /// Uma pausa: pode ser o fim.
    Paused,
    /// Terminou de falar.
    Finished,
    /// Ninguém falou.
    Silence,
}

#[derive(Debug, Default)]
pub(crate) struct Turn {
    samples: Vec<f32>,
    /// Janelas seguidas com fala, antes de ela contar como começada.
    onset: usize,
    speaking: bool,
    silent: usize,
    heard: usize,
    since_preview: usize,
}

impl Turn {
    pub(crate) fn push(&mut self, window: &[f32], speech: bool) -> Step {
        self.samples.extend_from_slice(window);
        self.heard += 1;
        if !self.speaking {
            return self.wait(speech);
        }
        self.since_preview += 1;
        self.silent = if speech { 0 } else { self.silent + 1 };
        if self.silent >= END || self.samples.len() >= LONGEST * WINDOW {
            Step::Finished
        } else if self.silent == PAUSE {
            self.since_preview = 0;
            Step::Paused
        } else if speech
            && self.since_preview >= PREVIEW
            && self.samples.len() < PREVIEW_UNTIL * WINDOW
        {
            self.since_preview = 0;
            Step::Preview
        } else {
            Step::Nothing
        }
    }

    fn wait(&mut self, speech: bool) -> Step {
        self.onset = if speech { self.onset + 1 } else { 0 };
        if self.onset >= START {
            self.speaking = true;
            return Step::Started;
        }
        let kept = (LEAD + self.onset) * WINDOW;
        if self.samples.len() > kept {
            self.samples.drain(..self.samples.len() - kept);
        }
        if self.heard >= PATIENCE {
            Step::Silence
        } else {
            Step::Nothing
        }
    }

    pub(crate) fn speaking(&self) -> bool {
        self.speaking
    }

    /// Silêncio seguido no fim, em janelas.
    pub(crate) fn silent(&self) -> usize {
        self.silent
    }

    pub(crate) fn samples(&self) -> &[f32] {
        &self.samples
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uma janela por letra: `f` é fala, `.` é silêncio.
    fn run(turn: &mut Turn, speech: bool, ms: usize) -> Vec<Step> {
        (0..windows(ms))
            .map(|_| turn.push(&[0.0; WINDOW], speech))
            .filter(|step| *step != Step::Nothing)
            .collect()
    }

    #[test]
    fn uma_fala_comeca_faz_pausa_e_termina() {
        let mut turn = Turn::default();
        assert_eq!(run(&mut turn, false, 1_000), []);
        assert_eq!(run(&mut turn, true, 800), [Step::Started]);
        assert_eq!(run(&mut turn, false, 850), [Step::Paused, Step::Finished]);
    }

    #[test]
    fn respirar_no_meio_da_frase_nao_a_encerra() {
        let mut turn = Turn::default();
        run(&mut turn, true, 600);
        assert_eq!(run(&mut turn, false, 500), [Step::Paused]);
        assert_eq!(run(&mut turn, true, 600), []);
        assert_eq!(turn.silent(), 0);
        assert_eq!(run(&mut turn, false, 850), [Step::Paused, Step::Finished]);
    }

    #[test]
    fn um_estalo_nao_e_fala_e_o_silencio_cansa() {
        let mut turn = Turn::default();
        assert_eq!(run(&mut turn, true, 40), []);
        assert_eq!(run(&mut turn, false, 7_000), []);
        assert!(!turn.speaking());
        assert!(run(&mut turn, false, 2_000).contains(&Step::Silence));
    }

    #[test]
    fn a_espera_nao_acumula_audio_mas_guarda_a_primeira_silaba() {
        let mut turn = Turn::default();
        run(&mut turn, false, 5_000);
        assert!(turn.samples().len() <= LEAD * WINDOW);
        run(&mut turn, true, 320);
        assert!(turn.samples().len() > windows(320) * WINDOW);
    }

    #[test]
    fn fala_longa_mostra_previas_e_uma_hora_e_cortada() {
        let mut turn = Turn::default();
        let steps = run(&mut turn, true, 61_000);
        assert_eq!(steps[..3], [Step::Started, Step::Preview, Step::Preview]);
        assert!(steps.contains(&Step::Finished));
        let previews = steps.iter().filter(|s| **s == Step::Preview).count();
        assert!(previews < 10, "{previews} prévias");
    }
}
