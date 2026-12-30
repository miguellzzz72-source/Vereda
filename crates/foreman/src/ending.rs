//! O fim: conferir a visão do pronto, item por item, e consertar o que faltou.

use crate::cycle::{Foreman, ForemanError, REPAIR_TITLE};
use crate::job::{Check, Criterion, Found, Progress, Proof, Stage};

impl Foreman {
    /// Confere cada parte da visão do pronto. `true` se tudo foi provado.
    pub(crate) async fn finish(&mut self) -> Result<bool, ForemanError> {
        let mut checks: Vec<Check> = Vec::new();
        for at in 0..self.job.criteria.len() {
            let Proof::Command(line) = self.job.criteria[at].proof.clone() else {
                continue;
            };
            let known = checks.iter().find(|check| check.line == line).cloned();
            let check = match known {
                Some(check) => check,
                None => {
                    checks.push(self.check(&line).await);
                    checks[checks.len() - 1].clone()
                }
            };
            let criterion = &mut self.job.criteria[at];
            criterion.found = if check.passed {
                Found::Proven
            } else {
                Found::Failed
            };
            // Uma prova que passou fala por si; de uma que falhou, interessa o fim da saída.
            let last = check.tail.trim().lines().last().unwrap_or_default();
            let last = if check.passed { "" } else { last };
            criterion.seen = last.chars().take(200).collect();
        }
        // O que as provas geraram não faz parte do resultado.
        self.copy.return_to(&self.job.point).await?;
        let read = |one: &Criterion| one.proof == Proof::Review;
        let items: Vec<&str> = self
            .job
            .criteria
            .iter()
            .filter(|one| read(one))
            .map(|one| one.what.as_str())
            .collect();
        if !items.is_empty() {
            let diff = self.copy.diff(&self.job.base).await?;
            let seen = self
                .brain
                .finish(&self.job.wanted(), &items, &diff, &checks)
                .await;
            // Sem quem julgue, o item fica sem prova, e isso aparece no relatório.
            let seen = seen.unwrap_or_default();
            let open = self
                .job
                .criteria
                .iter_mut()
                .filter(|one| one.proof == Proof::Review);
            for (criterion, (is_true, why)) in open.zip(seen) {
                criterion.found = if is_true {
                    Found::Proven
                } else {
                    Found::Failed
                };
                criterion.seen = why;
            }
        }
        self.save()?;
        Ok(self
            .job
            .criteria
            .iter()
            .all(|one| one.found == Found::Proven))
    }

    /// Mais uma etapa, com o que o fim mostrou que falta.
    pub(crate) fn repair(&mut self) -> Result<(), ForemanError> {
        let missing: Vec<&Criterion> = self
            .job
            .criteria
            .iter()
            .filter(|one| one.found != Found::Proven)
            .collect();
        let list: Vec<String> = missing
            .iter()
            .map(|one| format!("- {}. {}", one.what, one.seen))
            .collect();
        let proofs = missing.iter().filter_map(|one| match &one.proof {
            Proof::Command(line) => Some(line.clone()),
            Proof::Review => None,
        });
        let mut proofs: Vec<String> = proofs.collect();
        proofs.dedup();
        let order = format!(
            "Na conferência final, isto ainda não é verdade. Conserte sem quebrar o resto:\n{}",
            list.join("\n")
        );
        self.job.stages.push(Stage {
            title: REPAIR_TITLE.into(),
            order,
            proofs,
            progress: Progress::Todo,
            attempts: 0,
        });
        self.save()
    }
}
