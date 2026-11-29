use super::super::*;
use futures::executor::block_on;
use std::sync::Arc;

pub(super) struct Boundary {
    pub reply: Box<dyn Fn(HintScope, SystemHintDataRequest) -> SystemHintDataResult + Send + Sync>,
    pub effect: Box<dyn Fn(HintScope, SystemHintEffect) -> SystemHintEffectResult + Send + Sync>,
}

impl Boundary {
    pub fn new(
        reply: impl Fn(HintScope, SystemHintDataRequest) -> SystemHintDataResult + Send + Sync + 'static,
    ) -> Self {
        Self {
            reply: Box::new(reply),
            effect: Box::new(|_, _| panic!("Unexpected effect")),
        }
    }

    pub fn disconnected() -> Self {
        Self::new(|_, _| panic!("Unexpected read"))
    }
}

impl SystemHintHost for Boundary {
    fn start_read(
        &self,
        _: u64,
        scope: HintScope,
        request: SystemHintDataRequest,
        completion: Arc<SystemHintReadCompletion>,
    ) {
        completion.succeed((self.reply)(scope, request));
    }

    fn start_effect(
        &self,
        _: u64,
        scope: HintScope,
        effect: SystemHintEffect,
        completion: Arc<SystemHintEffectCompletion>,
    ) {
        completion.succeed((self.effect)(scope, effect));
    }

    fn cancel_request(&self, _: u64) {}
}

pub(super) fn composer(section: SystemHintSection) -> Arc<SystemHintComposer> {
    SystemHintComposer::new(vec![section], vec![section]).unwrap()
}

pub(super) fn run(
    composer: Arc<SystemHintComposer>,
    turn: SystemHintTurn,
    boundary: Boundary,
) -> Result<Option<String>, SystemHintError> {
    block_on(SystemHintOperation::new(composer, turn, Box::new(boundary)).run()).map(|hint| {
        hint.map(|hint| {
            let text = hint.render();
            let body = text
                .strip_prefix("<system_hint>\n")
                .unwrap()
                .split_once("\n\n")
                .unwrap()
                .1;
            body.strip_suffix("\n</system_hint>").unwrap().to_owned()
        })
    })
}

pub(super) fn simple(
    section: SystemHintSection,
    turn: SystemHintTurn,
) -> Result<Option<String>, SystemHintError> {
    run(composer(section), turn, Boundary::disconnected())
}
