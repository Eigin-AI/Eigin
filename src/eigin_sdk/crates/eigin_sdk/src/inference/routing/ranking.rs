use super::{
    scoring::{ChatComplexity, RankingProfile, RankingScore, score_model},
    scoring_observations::{apply_speed_observations, strongest},
    state::RoutingState,
    types::*,
};
use crate::clock::WallTime;

impl RoutingState {
    pub(super) fn score(
        &self,
        request: &RoutingRequest,
        model: &RoutingModel,
        reasoning: bool,
        now: WallTime,
    ) -> RankingScore {
        let profile = match request.context {
            RoutingContext::Watch => RankingProfile::Watch,
            RoutingContext::Call => RankingProfile::Call,
            RoutingContext::Chat if reasoning => RankingProfile::Chat {
                complexity: ChatComplexity::High,
            },
            RoutingContext::Chat => RankingProfile::Chat {
                complexity: ChatComplexity::Low,
            },
        };
        let mut score = score_model(&model.evidence, profile, request.language);
        let remote = self
            .remote_health
            .speed_estimates(&request.provider_id, &model.id, now);
        let local = self
            .speeds
            .estimates(&request.provider_id, &model.id, now.unix_seconds());
        apply_speed_observations(
            &mut score,
            strongest(local.latency, remote.latency, now.unix_seconds()),
            strongest(local.throughput, remote.throughput, now.unix_seconds()),
            now.unix_seconds(),
        );
        score
    }
}
