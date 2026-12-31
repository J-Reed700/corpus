//! What lives on this computer outside any pack and must outlive a replace:
//! lesson notes in the notebook, the deck target date, tangent and tutor
//! chats, the Verifier audit consent, the practice profile, drill schedules
//! and drill links, unsaved lab drafts, the source trust overrides, the
//! teaching findings on text the pack leaves as it was and the course plan of
//! an outline it leaves as it was.
//! Taken before the replaced course is deleted, which cascades or unlinks
//! them, and put back once the pack's course is written.
use super::{json_string, now};
use sourcework_core::shared::error::Result;
use sourcework_runtime::persistence::WriteTx;
use sqlx::{Row, SqliteConnection};
use std::collections::BTreeMap;

/// A tangent chat's place in a lesson: conversation, lesson, section index
/// and title, the selected passage, its context size and when it began.
type TangentLink = (
    String,
    String,
    Option<i64>,
    Option<String>,
    String,
    i64,
    i64,
);

/// The course's Verifier audit switch, web search and the consent given on
/// this computer, with its provider.
type VerifierConsent = (String, i64, Option<i64>, Option<String>);

/// What the learner typed about the interview they practise for: details,
/// language, interview time, company, role, revision and when it changed.
type PracticeProfile = (
    String,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
    i64,
    i64,
);

/// A lesson's drill schedule: lesson, stability, difficulty, last review,
/// due time, interval, reviews and lapses.
type LessonSchedule = (String, f64, f64, i64, i64, i64, i64, i64);

/// A drill of the course and the lesson it was built from.
type DrillLink = (String, Option<String>);

/// An unsaved lab draft: activity, its revision, the draft's revision, the
/// files and when they changed.
type LabDraft = (String, i64, i64, String, i64);

/// The learner's trust override of one source: source, level, note and when
/// it was set.
type SourceOverride = (String, String, Option<String>, i64);

pub(super) struct LocalLinks {
    journal_id: Option<String>,
    deck_target: Option<i64>,
    notes: Vec<(String, String, i64)>,
    tangents: Vec<TangentLink>,
    /// Each tutor chat's id and the lesson it was opened from.
    tutor_chats: Vec<(String, Option<String>)>,
    verifier: Option<VerifierConsent>,
    practice_profile: Option<PracticeProfile>,
    lesson_schedules: Vec<LessonSchedule>,
    drills: Vec<DrillLink>,
    lab_drafts: Vec<LabDraft>,
    source_overrides: Vec<SourceOverride>,
    /// The course's teaching findings, whole rows as a JSON array.
    teaching_findings: String,
    /// The text those findings are about.
    part_texts: BTreeMap<String, String>,
    plan: SavedPlan,
}

/// The course plan with the learner's changes to it, for the outline it was
/// made for.
struct SavedPlan {
    outline: Outline,
    /// Each lesson's entry: lesson, entry, its revision and when it was made.
    entries: Vec<(String, String, i64, i64)>,
    /// The entries that changes replaced: lesson, revision, entry and when.
    history: Vec<(String, i64, String, i64)>,
}

/// Each lesson's id, title and objective, in course order.
pub(super) type Outline = Vec<(String, String, String)>;

pub(super) async fn outline(
    connection: &mut SqliteConnection,
    program_id: &str,
) -> Result<Outline> {
    Ok(sqlx::query_as(
        "SELECT l.id,l.title,l.objective FROM learning_lessons l JOIN learning_modules m ON m.id=l.module_id WHERE l.program_id=? ORDER BY m.ordinal,l.ordinal",
    )
    .bind(program_id)
    .fetch_all(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

/// The text a teaching finding can be about, under `<lesson>:<site>:<index>`
/// as the finding's row names it. A finding lapses once that text changes, so
/// only the same text takes it back.
async fn part_texts(
    connection: &mut SqliteConnection,
    program_id: &str,
) -> Result<BTreeMap<String, String>> {
    let parts: Vec<(String, String, i64, String)> = sqlx::query_as(
        "SELECT b.lesson_id,'section',b.ordinal,json_array(b.kind,b.title,b.body,json(b.rubric_json)) FROM learning_blocks b JOIN learning_lessons l ON l.id=b.lesson_id WHERE l.program_id=?1 UNION ALL SELECT c.lesson_id,'question',row_number() OVER (PARTITION BY c.lesson_id ORDER BY c.rowid)-1,json_array(c.format,c.prompt,json(c.options_json),json(c.left_items_json),json(k.key_json),k.explanation) FROM learning_assessment_candidates c JOIN learning_lessons l ON l.id=c.lesson_id LEFT JOIN learning_assessment_answer_keys k ON k.candidate_id=c.id WHERE l.program_id=?1 AND c.origin IN ('lesson','migrated') ORDER BY 1,2,3",
    )
    .bind(program_id)
    .fetch_all(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    for (lesson, site, index, text) in parts {
        texts
            .entry(format!("{lesson}:lesson:"))
            .or_default()
            .push_str(&text);
        texts.insert(format!("{lesson}:{site}:{index}"), text);
    }
    Ok(texts)
}

pub(super) async fn snapshot(
    connection: &mut SqliteConnection,
    program_id: &str,
) -> Result<LocalLinks> {
    let journal_id = sqlx::query_scalar::<_, Option<String>>(
        "SELECT journal_id FROM learning_memory WHERE program_id=?",
    )
    .bind(program_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?
    .flatten();
    let deck_target = sqlx::query_scalar::<_, i64>(
        "SELECT t.target_at FROM study_deck_targets t JOIN learning_memory m ON m.deck_id=t.deck_id WHERE m.program_id=?",
    )
    .bind(program_id)
    .fetch_optional(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let notes = sqlx::query(
        "SELECT lesson_id,note_id,created_at FROM learning_lesson_note_links WHERE program_id=? ORDER BY rowid",
    )
    .bind(program_id)
    .fetch_all(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?
    .into_iter()
    .map(|row| (row.get("lesson_id"), row.get("note_id"), row.get("created_at")))
    .collect();
    let tangents = sqlx::query_as(
        "SELECT conversation_id,lesson_id,section_index,section_title,selected_text,context_message_count,created_at FROM learning_tangents WHERE program_id=? ORDER BY created_at,conversation_id",
    )
    .bind(program_id)
    .fetch_all(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let tutor_chats = sqlx::query_as("SELECT id,lesson_id FROM conversations WHERE program_id=?")
        .bind(program_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let verifier = sqlx::query_as(
        "SELECT verifier_audit,verifier_web_search,verifier_consent_at,verifier_consent_provider FROM learning_programs WHERE id=?",
    )
    .bind(program_id)
    .fetch_optional(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let practice_profile = sqlx::query_as(
        "SELECT details,language,interview_at,company,role,revision,updated_at FROM learning_practice_profiles WHERE program_id=?",
    )
    .bind(program_id)
    .fetch_optional(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let lesson_schedules = sqlx::query_as(
        "SELECT lesson_id,stability,difficulty,last_reviewed_at,due_at,interval_days,review_count,lapses FROM learning_drill_lesson_schedules WHERE program_id=?",
    )
    .bind(program_id)
    .fetch_all(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let drills = sqlx::query_as("SELECT id,lesson_id FROM learning_drills WHERE program_id=?")
        .bind(program_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let lab_drafts = sqlx::query_as(
        "SELECT activity_id,activity_revision,draft_revision,files_json,updated_at FROM learning_practical_drafts WHERE program_id=?",
    )
    .bind(program_id)
    .fetch_all(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let source_overrides = sqlx::query_as(
        "SELECT source_id,level,note,set_at FROM source_trust_overrides WHERE scope='source' AND program_id=?",
    )
    .bind(program_id)
    .fetch_all(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let teaching_findings = sqlx::query_scalar(
        "SELECT json_group_array(json_object('lesson_id',f.lesson_id,'finding_key',f.finding_key,'identity',f.identity,'kind',f.kind,'site',f.site,'unit_index',f.unit_index,'unit_title',f.unit_title,'unit_sha256',f.unit_sha256,'note',f.note,'summary',f.summary,'passage',f.passage,'sentence',f.sentence,'repairs',f.repairs,'state',f.state,'job_id',f.job_id,'found_at',f.found_at,'kept_at',f.kept_at,'resolution',f.resolution,'resolved_at',f.resolved_at,'part_changed_at',f.part_changed_at)) FROM learning_lesson_teaching_findings f JOIN learning_lessons l ON l.id=f.lesson_id WHERE l.program_id=?",
    )
    .bind(program_id)
    .fetch_one(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let part_texts = part_texts(connection, program_id).await?;
    let plan = SavedPlan {
        outline: outline(connection, program_id).await?,
        entries: sqlx::query_as(
            "SELECT e.lesson_id,e.entry_json,e.entry_revision,e.created_at FROM learning_course_plan_lessons e JOIN learning_programs p ON p.id=e.program_id AND p.content_revision=e.outline_revision WHERE e.program_id=?",
        )
        .bind(program_id)
        .fetch_all(&mut *connection)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?,
        history: sqlx::query_as(
            "SELECT h.lesson_id,h.entry_revision,h.entry_json,h.replaced_at FROM learning_course_plan_entry_history h JOIN learning_programs p ON p.id=h.program_id AND p.content_revision=h.outline_revision WHERE h.program_id=?",
        )
        .bind(program_id)
        .fetch_all(&mut *connection)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?,
    };
    Ok(LocalLinks {
        journal_id,
        deck_target,
        notes,
        tangents,
        tutor_chats,
        verifier,
        practice_profile,
        lesson_schedules,
        drills,
        lab_drafts,
        source_overrides,
        teaching_findings,
        part_texts,
        plan,
    })
}

/// Put back onto the imported course what this computer held for the one it
/// replaced. Whatever belongs to a lesson, activity or source returns only
/// where the imported course still has it, a teaching finding only where its
/// text is the same, and the course plan only onto the same outline; the
/// learner's own settings win over what the pack carries.
pub(super) async fn restore(tx: &mut WriteTx, program_id: &str, saved: LocalLinks) -> Result<()> {
    if saved.journal_id.is_some() || !saved.notes.is_empty() {
        sqlx::query("INSERT OR IGNORE INTO learning_memory(program_id,journal_id,deck_id,created_at) VALUES(?,NULL,NULL,?)")
            .bind(program_id)
            .bind(now())
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    if let Some(journal_id) = &saved.journal_id {
        sqlx::query("UPDATE learning_memory SET journal_id=? WHERE program_id=? AND journal_id IS NULL AND EXISTS(SELECT 1 FROM journals WHERE id=?)")
            .bind(journal_id)
            .bind(program_id)
            .bind(journal_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    if let Some(target_at) = saved.deck_target {
        sqlx::query(
            "INSERT OR REPLACE INTO study_deck_targets(deck_id,target_at) SELECT m.deck_id,? FROM learning_memory m WHERE m.program_id=? AND m.deck_id IS NOT NULL AND EXISTS(SELECT 1 FROM study_decks d WHERE d.id=m.deck_id)",
        )
        .bind(target_at)
        .bind(program_id)
        .execute(&mut **tx)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    for (lesson_id, note_id, created_at) in saved.notes {
        sqlx::query("INSERT OR IGNORE INTO learning_lesson_note_links(program_id,lesson_id,note_id,created_at) SELECT ?,?,?,? WHERE EXISTS(SELECT 1 FROM learning_lessons WHERE program_id=? AND id=?) AND EXISTS(SELECT 1 FROM daily_notes_workspace WHERE id=?)")
            .bind(program_id)
            .bind(&lesson_id)
            .bind(&note_id)
            .bind(created_at)
            .bind(program_id)
            .bind(&lesson_id)
            .bind(&note_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    // The lesson's module comes from the imported course, where it may have moved.
    for (
        conversation_id,
        lesson_id,
        section_index,
        section_title,
        selected_text,
        context,
        created_at,
    ) in saved.tangents
    {
        sqlx::query("INSERT OR IGNORE INTO learning_tangents(conversation_id,program_id,module_id,lesson_id,section_index,section_title,selected_text,context_message_count,created_at) SELECT ?,l.program_id,l.module_id,l.id,?,?,?,?,? FROM learning_lessons l WHERE l.program_id=? AND l.id=? AND EXISTS(SELECT 1 FROM conversations WHERE id=?)")
            .bind(&conversation_id)
            .bind(section_index)
            .bind(&section_title)
            .bind(&selected_text)
            .bind(context)
            .bind(created_at)
            .bind(program_id)
            .bind(&lesson_id)
            .bind(&conversation_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    for (conversation_id, lesson_id) in saved.tutor_chats {
        sqlx::query("UPDATE conversations SET program_id=?,lesson_id=(SELECT id FROM learning_lessons WHERE program_id=? AND id=?) WHERE id=?")
            .bind(program_id)
            .bind(program_id)
            .bind(&lesson_id)
            .bind(&conversation_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    if let Some((audit, web_search, consent_at, provider)) = saved.verifier {
        sqlx::query("UPDATE learning_programs SET verifier_audit=?,verifier_web_search=?,verifier_consent_at=?,verifier_consent_provider=? WHERE id=?")
            .bind(audit)
            .bind(web_search)
            .bind(consent_at)
            .bind(provider)
            .bind(program_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    if let Some((details, language, interview_at, company, role, revision, updated_at)) =
        saved.practice_profile
    {
        sqlx::query("INSERT OR REPLACE INTO learning_practice_profiles(program_id,details,language,interview_at,company,role,revision,updated_at) VALUES(?,?,?,?,?,?,?,?)")
            .bind(program_id)
            .bind(details)
            .bind(language)
            .bind(interview_at)
            .bind(company)
            .bind(role)
            .bind(revision)
            .bind(updated_at)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    for (
        lesson_id,
        stability,
        difficulty,
        last_reviewed_at,
        due_at,
        interval_days,
        review_count,
        lapses,
    ) in saved.lesson_schedules
    {
        sqlx::query("INSERT OR REPLACE INTO learning_drill_lesson_schedules(program_id,lesson_id,stability,difficulty,last_reviewed_at,due_at,interval_days,review_count,lapses) SELECT ?,?,?,?,?,?,?,?,? WHERE EXISTS(SELECT 1 FROM learning_lessons WHERE program_id=? AND id=?)")
            .bind(program_id)
            .bind(&lesson_id)
            .bind(stability)
            .bind(difficulty)
            .bind(last_reviewed_at)
            .bind(due_at)
            .bind(interval_days)
            .bind(review_count)
            .bind(lapses)
            .bind(program_id)
            .bind(&lesson_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    for (drill_id, lesson_id) in saved.drills {
        sqlx::query("UPDATE learning_drills SET program_id=?,lesson_id=(SELECT id FROM learning_lessons WHERE program_id=? AND id=?) WHERE id=?")
            .bind(program_id)
            .bind(program_id)
            .bind(&lesson_id)
            .bind(&drill_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    for (activity_id, activity_revision, draft_revision, files_json, updated_at) in saved.lab_drafts
    {
        sqlx::query("INSERT OR REPLACE INTO learning_practical_drafts(program_id,activity_id,activity_revision,draft_revision,files_json,updated_at) SELECT ?,?,?,?,?,? WHERE EXISTS(SELECT 1 FROM learning_practical_activities WHERE program_id=? AND id=? AND revision=?)")
            .bind(program_id)
            .bind(&activity_id)
            .bind(activity_revision)
            .bind(draft_revision)
            .bind(&files_json)
            .bind(updated_at)
            .bind(program_id)
            .bind(&activity_id)
            .bind(activity_revision)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    for (source_id, level, note, set_at) in saved.source_overrides {
        sqlx::query("INSERT OR REPLACE INTO source_trust_overrides(scope,program_id,source_id,level,note,set_at) SELECT 'source',?,?,?,?,? WHERE EXISTS(SELECT 1 FROM learning_source_library WHERE program_id=? AND id=?)")
            .bind(program_id)
            .bind(&source_id)
            .bind(&level)
            .bind(note)
            .bind(set_at)
            .bind(program_id)
            .bind(&source_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    let imported = part_texts(tx, program_id).await?;
    let unchanged: Vec<&String> = saved
        .part_texts
        .iter()
        .filter(|(part, text)| imported.get(*part) == Some(*text))
        .map(|(part, _)| part)
        .collect();
    sqlx::query(
        "INSERT INTO learning_lesson_teaching_findings(lesson_id,finding_key,identity,kind,site,unit_index,unit_title,unit_sha256,note,summary,passage,sentence,repairs,state,job_id,found_at,kept_at,resolution,resolved_at,part_changed_at) SELECT json_extract(f.value,'$.lesson_id'),json_extract(f.value,'$.finding_key'),json_extract(f.value,'$.identity'),json_extract(f.value,'$.kind'),json_extract(f.value,'$.site'),json_extract(f.value,'$.unit_index'),json_extract(f.value,'$.unit_title'),json_extract(f.value,'$.unit_sha256'),json_extract(f.value,'$.note'),json_extract(f.value,'$.summary'),json_extract(f.value,'$.passage'),json_extract(f.value,'$.sentence'),json_extract(f.value,'$.repairs'),json_extract(f.value,'$.state'),json_extract(f.value,'$.job_id'),json_extract(f.value,'$.found_at'),json_extract(f.value,'$.kept_at'),json_extract(f.value,'$.resolution'),json_extract(f.value,'$.resolved_at'),json_extract(f.value,'$.part_changed_at') FROM json_each(?) f WHERE json_extract(f.value,'$.lesson_id') || ':' || json_extract(f.value,'$.site') || ':' || COALESCE(json_extract(f.value,'$.unit_index'),'') IN (SELECT value FROM json_each(?))",
    )
    .bind(&saved.teaching_findings)
    .bind(json_string(&unchanged)?)
    .execute(&mut **tx)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    restore_plan(tx, program_id, saved.plan).await
}

/// The plan is keyed on the outline's revision, which the import has moved.
async fn restore_plan(tx: &mut WriteTx, program_id: &str, plan: SavedPlan) -> Result<()> {
    if outline(tx, program_id).await? != plan.outline {
        return Ok(());
    }
    for (lesson_id, entry_json, entry_revision, created_at) in plan.entries {
        sqlx::query("INSERT INTO learning_course_plan_lessons(program_id,outline_revision,lesson_id,entry_json,entry_revision,created_at) SELECT id,content_revision,?,?,?,? FROM learning_programs WHERE id=?")
            .bind(&lesson_id)
            .bind(&entry_json)
            .bind(entry_revision)
            .bind(created_at)
            .bind(program_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    for (lesson_id, entry_revision, entry_json, replaced_at) in plan.history {
        sqlx::query("INSERT INTO learning_course_plan_entry_history(program_id,outline_revision,lesson_id,entry_revision,entry_json,replaced_at) SELECT id,content_revision,?,?,?,? FROM learning_programs WHERE id=?")
            .bind(&lesson_id)
            .bind(entry_revision)
            .bind(&entry_json)
            .bind(replaced_at)
            .bind(program_id)
            .execute(&mut **tx)
            .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    Ok(())
}
