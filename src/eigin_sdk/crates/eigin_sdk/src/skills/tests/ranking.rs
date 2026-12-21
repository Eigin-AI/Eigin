use crate::skills::*;

fn vector(values: &[f64]) -> RetrievalEmbedding {
    RetrievalEmbedding {
        embedding_space: EmbeddingSpace {
            model: "context".into(),
            revision: "1".into(),
            encoding: "mean".into(),
        },
        values: values.to_vec(),
    }
}

fn part(text: &str) -> SkillQueryPart {
    SkillQueryPart {
        text: text.into(),
        embedding: Some(vector(&[1., 0.])),
    }
}

fn skill(id: &str) -> SkillCandidate {
    SkillCandidate {
        id: id.into(),
        name: "GitLab".into(),
        descriptor: "repos".into(),
        tool_keys: vec!["private__list_issues".into()],
        embedding: Some(vector(&[0., 1.])),
    }
}

fn matches(expected: &[(&str, f64)]) -> SkillRanking {
    SkillRanking::Matches {
        hits: expected
            .iter()
            .map(|(id, score)| SkillMatch {
                id: (*id).into(),
                score: *score,
            })
            .collect(),
    }
}

#[test]
fn best_tier_controls_search_and_hints() {
    let run =
        |text, threshold| rank_skills(vec![part(text)], vec![skill("mcp__team")], threshold, 5);
    for query in ["list issues repos", "issue", "mcp", "repo"] {
        assert_eq!(run(query, 0.3), matches(&[("mcp__team", 0.5)]));
        assert_eq!(run(query, 0.55), matches(&[]));
    }
    assert_eq!(run("git issues", 0.6), matches(&[("mcp__team", 0.6)]));
    assert_eq!(run("private gi the lab", 0.3), matches(&[]));
}

#[test]
fn best_part_wins_and_ties_are_limited_after_sorting() {
    let mut second = part("other");
    second.embedding = Some(vector(&[0., 1.]));
    let candidates = ["zulu", "bravo", "alpha"].map(skill).to_vec();
    assert_eq!(
        rank_skills(vec![part("git"), second], candidates, 0.55, 2),
        matches(&[("alpha", 1.), ("bravo", 1.)])
    );
}

#[test]
fn exact_identity_is_a_whole_phrase_inside_one_part() {
    let mut candidate = skill("mcp__team");
    candidate.name = "Åben Kalender".into();
    candidate.embedding = None;
    let run = |parts, limit| rank_skills(parts, vec![candidate.clone()], 0.3, limit);
    for text in ["please A\u{30a}BEN kalender now", "mcp__team"] {
        assert_eq!(run(vec![part(text)], 5), matches(&[("mcp__team", 1.)]));
        assert_eq!(run(vec![part(text)], 0), matches(&[]));
    }
    assert_eq!(
        run(vec![part("Åben"), part("Kalender")], 5),
        SkillRanking::Unavailable
    );
}

#[test]
fn incompatible_or_invalid_vectors_cannot_support_prefixes() {
    let query = part("git");
    let mut invalid = vec![None];
    for values in [
        &[][..],
        &[1.],
        &[0., 0.],
        &[f64::NAN, 0.],
        &[1., f64::INFINITY],
    ] {
        invalid.push(Some(vector(values)));
    }
    let mut other = vector(&[1., 0.]);
    other.embedding_space.model = "other".into();
    invalid.push(Some(other));
    let mut other = vector(&[1., 0.]);
    other.embedding_space.revision = "2".into();
    invalid.push(Some(other));
    let mut other = vector(&[1., 0.]);
    other.embedding_space.encoding = "sum".into();
    invalid.push(Some(other));
    for embedding in invalid {
        let candidate = SkillCandidate {
            embedding,
            ..skill("missing")
        };
        assert_eq!(
            rank_skills(vec![query.clone()], vec![candidate.clone()], 0.3, 5),
            SkillRanking::Unavailable
        );
        assert_eq!(
            rank_skills(vec![query.clone()], vec![candidate, skill("valid")], 0.3, 5),
            matches(&[("valid", 0.6)])
        );
    }
}

#[test]
fn unavailable_is_distinct_from_orthogonal_and_empty() {
    let run = |q, skills| rank_skills(vec![q], skills, 0.3, 5);
    let mut query = part("unrelated");
    assert_eq!(run(query.clone(), vec![skill("team")]), matches(&[]));
    query.embedding = None;
    assert_eq!(
        run(query.clone(), vec![skill("team")]),
        SkillRanking::Unavailable
    );
    assert_eq!(run(query, vec![]), matches(&[]));
    assert_eq!(
        run(part(""), vec![skill("team")]),
        SkillRanking::Unavailable
    );
}

#[test]
fn a_prefix_must_end_at_a_grapheme_boundary_in_either_direction() {
    for (query, name) in [("git", "git\u{338}lab"), ("git\u{338}lab", "git")] {
        let candidate = SkillCandidate {
            name: name.into(),
            ..skill("server")
        };
        assert_eq!(
            rank_skills(vec![part(query)], vec![candidate], 0.55, 4),
            matches(&[])
        );
    }
}

#[test]
fn explicit_search_returns_five_body_matches_while_hints_omit_them() {
    let defaults = skill_ranking_defaults();
    let candidates = ["six", "five", "four", "three", "two", "one"]
        .map(skill)
        .to_vec();
    let search = rank_skills(
        vec![part("issues")],
        candidates.clone(),
        defaults.search_threshold,
        defaults.search_limit,
    );
    assert_eq!(
        search,
        matches(&[
            ("five", 0.5),
            ("four", 0.5),
            ("one", 0.5),
            ("six", 0.5),
            ("three", 0.5)
        ])
    );
    let hints = rank_skills(
        vec![part("issues")],
        candidates,
        defaults.hint_threshold,
        defaults.hint_limit,
    );
    assert_eq!(hints, matches(&[]));
}
