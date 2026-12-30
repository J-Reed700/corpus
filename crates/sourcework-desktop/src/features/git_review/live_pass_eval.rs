//! Ignored live-model pass eval, wired to `crate::tests::live_llama_cpp` in
//! `sourcework-desktop` and delegating to `sourcework_review::tests::pass_eval`.

use sourcework_core::shared::Result;

#[tokio::test]
#[ignore = "requires SOURCEWORK_LLAMACPP_SETTINGS and SOURCEWORK_REVIEW_EVAL_OUT; makes real model requests"]
async fn live_pass_eval() -> Result<()> {
    let llm = crate::tests::live_llama_cpp::live_model().await?;
    sourcework_review::tests::pass_eval::run_live_pass_eval(llm).await
}
