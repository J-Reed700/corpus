//! Stands in for `sourcework_learning::practice::interview_answers::tests`, which declared this eval.

use serde_json::{json, Value};
use sourcework_core::application::ports::llm_port::{CompletionRequest, CompletionResponse};
use sourcework_core::application::ports::LLMPort;
use sourcework_core::shared::error::Result;
use sourcework_learning::dto::LearningSourceVersionDto;
use sourcework_learning::practice::interview_answers::interview_answer_review;
use sourcework_learning::practice::interview_answers::interview_evidence::EvidenceBank;
use sourcework_learning::practice::interview_answers::test_support::{plan, source, standard};
use sourcework_learning::practice::interview_answers::*;
use sourcework_learning::practice::practical_generation::invalid;

#[path = "../practice/interview_answer_live_tests.rs"]
mod live_tests;
