use crate::local::Repository;

pub(super) struct Track {
    pub id: String,
    pub name: String,
    pub goal: String,
    pub milestones: Vec<Milestone>,
}

pub(super) struct Milestone {
    pub id: String,
    pub name: String,
    pub purpose: String,
    pub heading: String,
    pub outcomes: Vec<String>,
}

fn field<'a>(source: &'a str, prefix: &str) -> Option<&'a str> {
    source
        .lines()
        .find_map(|line| line.strip_prefix(prefix))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn outline<'a>(source: &'a str, id: &str) -> Option<(&'a str, &'a str)> {
    let target = format!("](milestones/{id}.md)");
    source.lines().find_map(|line| {
        let (label, rest) = line.strip_prefix("| [")?.split_once(&target)?;
        let purpose = rest.trim().strip_prefix('|')?.trim_end_matches('|').trim();
        Some((label, purpose))
    })
}

fn outcomes(source: &str) -> Vec<String> {
    source
        .lines()
        .skip_while(|line| line.trim() != "## Outcomes")
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .filter(|line| {
            line.starts_with("- [ ] ") || line.starts_with("- [x] ") || line.starts_with("- [X] ")
        })
        .map(|line| line[2..].to_owned())
        .collect()
}

impl Track {
    pub fn read(repo: &Repository, id: String) -> Option<Self> {
        let (source, ids) = repo.track(&id).ok()?;
        let milestones = ids
            .into_iter()
            .map(|key| {
                let doc = repo.milestone(&id, &key).unwrap_or_default();
                let heading = field(&doc, "# ").unwrap_or(&key);
                let (name, purpose) = outline(&source, &key).unwrap_or((&key, heading));
                Milestone {
                    name: name.into(),
                    purpose: purpose.into(),
                    heading: heading.into(),
                    outcomes: outcomes(&doc),
                    id: key,
                }
            })
            .collect();
        Some(Self {
            name: field(&source, "# ").unwrap_or(&id).into(),
            goal: field(&source, "**Goal:**").unwrap_or("").into(),
            id,
            milestones,
        })
    }
}
