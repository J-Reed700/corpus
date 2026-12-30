//! Every feature that writes a document's tags holds the container's one tag service.
use crate::tests::common::setup_test_container;
use std::sync::Arc;

#[tokio::test]
async fn the_container_hands_one_tag_service_to_tags_and_file_metadata() -> anyhow::Result<()> {
    let container = setup_test_container().await?;

    let apply = container.apply_tags_use_case();
    let file_metadata = container.update_file_metadata_use_case();

    assert!(Arc::ptr_eq(
        apply.tag_service(),
        file_metadata.tag_service()
    ));
    Ok(())
}
