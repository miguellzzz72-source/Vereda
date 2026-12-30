//! O começo de um trabalho.

use std::path::Path;

use crate::copy::Copy;
use crate::cycle::ForemanError;
use crate::job::{Job, Shelf, Status, Ways};
use crate::permit::Autonomy;

/// Abre um trabalho novo: a cópia e o registro. Nada é pensado nem feito ainda.
pub async fn open(
    shelf: &Shelf,
    project: &Path,
    goal: &str,
    autonomy: Autonomy,
) -> Result<(Job, Copy), ForemanError> {
    let id = shelf.new_id();
    let (copy, pending) = Copy::create(project, &shelf.copy_of(&id)?).await?;
    let base = copy.point().await?;
    let mut job = Job {
        id,
        goal: goal.to_owned(),
        ways: Ways::default(),
        wishes: Vec::new(),
        project: project.to_owned(),
        inside: copy.inside().to_owned(),
        autonomy,
        point: base.clone(),
        base,
        status: Status::Planning,
        criteria: Vec::new(),
        stages: Vec::new(),
        before: Vec::new(),
        decisions: Vec::new(),
        left: Vec::new(),
        replans: 0,
    };
    if pending {
        job.leave("Suas mudanças fora de commit não entraram na cópia; confira ao juntar".into());
    }
    shelf.save(&job)?;
    Ok((job, copy))
}
