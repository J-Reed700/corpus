//! Stands in for `sourcework_learning::lessons::generation_jobs`, which declared these evals.

use sourcework_core::shared::error::{AppError, Result};
use sourcework_learning::curriculum_repository::LearningCurriculumRepository;
use sourcework_learning::dto::{LearningPreparation, LearningProgramStatus};
use sourcework_learning::lessons::generation_jobs::*;
use sourcework_learning::repository::LearningRepository;
use sourcework_learning::service;
use std::sync::Arc;

#[path = "../lessons/live_lesson_tests.rs"]
mod live_lesson_tests;
