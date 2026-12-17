use super::super::{
    ConversationBlockKind, ConversationContentBlock, conversation_split_content_blocks,
};

pub(super) fn split(text: &str, streaming: bool) -> Vec<ConversationContentBlock> {
    conversation_split_content_blocks(text, "m", streaming)
}

pub(super) fn expect(text: &str, streaming: bool, expected: &[(ConversationBlockKind, &str)]) {
    let blocks = split(text, streaming);
    assert_eq!(blocks.len(), expected.len(), "{text:?}: {blocks:?}");
    for (index, (block, (kind, body))) in blocks.iter().zip(expected).enumerate() {
        assert_eq!(block.id, format!("m-block-{index}"));
        assert_eq!(&block.kind, kind, "{text:?}");
        assert_eq!(block.text, *body, "{text:?}");
        if *kind != ConversationBlockKind::Code {
            assert_eq!(block.language, None);
        }
    }
}
