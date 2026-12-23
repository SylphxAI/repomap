use super::*;

pub(super) const KIND: &str = "literal";
pub(super) struct Literals;
impl IdentitySource for Literals {
    fn kind(&self) -> &'static str {
        KIND
    }
    fn published(&self, member: &Member) -> Vec<Published> {
        member
            .index
            .files
            .iter()
            .flat_map(|file| {
                file.contracts.iter().filter(|c| c.defines).map(|c| Published {
                    kind: KIND.into(),
                    key: c.key.clone(),
                    dir: file.path.clone(),
                })
            })
            .collect()
    }
    fn consumed(&self, member: &Member) -> Vec<Consumed> {
        member
            .index
            .files
            .iter()
            .enumerate()
            .flat_map(|(i, file)| {
                file.contracts
                    .iter()
                    .filter(|c| !c.defines)
                    .map(move |c| Consumed { file: i as u32, candidates: vec![(c.key.clone(), None)] })
            })
            .collect()
    }
}
