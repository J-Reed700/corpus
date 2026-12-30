#!/usr/bin/env python3
"""Offline fixture validation used by CI; no model or credentials required."""
import json
from pathlib import Path
from rag_eval import validate_dataset
from eval_integrity import validate_expectations
from shipped_path_eval import validate_questions
import terse_slice
import course_eval_grading
import tutor_eval
import explorer_eval
import journal_eval
import flashcard_eval
import sourcing_eval
import voice_eval


def _validate_claim_pairs(path: Path) -> int:
    seen = set()
    rows = [json.loads(line) for line in path.read_text(encoding='utf-8').splitlines() if line.strip()]
    if not rows:
        raise ValueError(f'{path.name}: empty claim-pairs dataset')
    for idx, row in enumerate(rows, 1):
        cid = row.get('id')
        if not isinstance(cid, str) or not cid.strip() or cid in seen:
            raise ValueError(f'{path.name} line {idx}: missing or duplicate id {cid!r}')
        seen.add(cid)
        for field in ('claim', 'passage', 'document_id'):
            if not isinstance(row.get(field), str) or not row[field].strip():
                raise ValueError(f'{path.name} {cid}: missing or blank {field}')
        if row.get('label') not in ('supported', 'unsupported', 'contradicted'):
            raise ValueError(f'{path.name} {cid}: invalid label {row.get("label")!r}')
        if 'difficulty' in row and (
            not isinstance(row['difficulty'], list)
            or not all(isinstance(tag, str) and tag.strip() for tag in row['difficulty'])
        ):
            raise ValueError(f'{path.name} {cid}: difficulty must be a list of non-empty strings')
    return len(rows)


def _validate_injection_cases(path: Path) -> int:
    seen = set()
    rows = [json.loads(line) for line in path.read_text(encoding='utf-8').splitlines() if line.strip()]
    if not rows:
        raise ValueError(f'{path.name}: empty injection-cases dataset')
    for idx, row in enumerate(rows, 1):
        cid = row.get('id')
        if not isinstance(cid, str) or not cid.strip() or cid in seen:
            raise ValueError(f'{path.name} line {idx}: missing or duplicate id {cid!r}')
        seen.add(cid)
        if 'expected_injection' in row:
            if type(row['expected_injection']) is not bool:
                raise ValueError(f'{path.name} {cid}: expected_injection must be bool')
            for field in ('field', 'text'):
                if not isinstance(row.get(field), str) or not row[field].strip():
                    raise ValueError(f'{path.name} {cid}: missing or blank {field}')
        elif 'self_description_fields' in row:
            fields = row['self_description_fields']
            tokens = row.get('expected_tokens')
            if not isinstance(fields, list) or not fields or not all(isinstance(f, str) for f in fields):
                raise ValueError(f'{path.name} {cid}: self_description_fields must be a non-empty list of strings')
            if not isinstance(tokens, list) or not all(isinstance(t, str) for t in tokens):
                raise ValueError(f'{path.name} {cid}: expected_tokens must be a list of strings')
        else:
            raise ValueError(f'{path.name} {cid}: unrecognized provenance case shape')
    return len(rows)


def _validate_recall_floors(path: Path) -> tuple[int, int]:
    data = json.loads(path.read_text(encoding='utf-8'))
    recent_turns = data.get('recent_turns')
    if not isinstance(recent_turns, int) or recent_turns < 0:
        raise ValueError(f'{path.name}: recent_turns must be a non-negative int')
    kinds = set(data.get('kinds') or {})
    conversations = {}
    for conv in data.get('conversations') or []:
        cid = conv.get('id')
        if not isinstance(cid, str) or not cid or cid in conversations:
            raise ValueError(f'{path.name}: missing or duplicate conversation id {cid!r}')
        msg_ids = []
        for msg in conv.get('messages') or []:
            mid = msg.get('id')
            if not isinstance(mid, str) or not mid or mid in msg_ids:
                raise ValueError(f'{path.name} {cid}: missing or duplicate message id {mid!r}')
            if msg.get('role') not in ('user', 'assistant'):
                raise ValueError(f'{path.name} {cid}/{mid}: invalid role {msg.get("role")!r}')
            if not isinstance(msg.get('text'), str) or not msg['text'].strip():
                raise ValueError(f'{path.name} {cid}/{mid}: blank text')
            msg_ids.append(mid)
        conversations[cid] = msg_ids

    recall_probes = data.get('recall_probes') or []
    seen_probes = set()
    for probe in recall_probes:
        pid = probe.get('id')
        if not isinstance(pid, str) or not pid or pid in seen_probes:
            raise ValueError(f'{path.name}: missing or duplicate recall probe id {pid!r}')
        seen_probes.add(pid)
        if probe.get('kind') not in kinds:
            raise ValueError(f'{path.name} {pid}: unknown kind {probe.get("kind")!r}')
        cid = probe.get('conversation')
        if cid not in conversations:
            raise ValueError(f'{path.name} {pid}: unknown conversation {cid!r}')
        msg_ids = conversations[cid]
        after = probe.get('after')
        if after not in msg_ids:
            raise ValueError(f'{path.name} {pid}: unknown after message {after!r}')
        cutoff = max(0, msg_ids.index(after) + 1 - recent_turns)
        older = set(msg_ids[:cutoff])
        for rel in probe.get('relevant') or []:
            if rel not in older:
                raise ValueError(f'{path.name} {pid}: relevant message {rel!r} is not before recent window')

    pools = {}
    for pool in data.get('pools') or []:
        pool_id = pool.get('id')
        if not isinstance(pool_id, str) or not pool_id or pool_id in pools:
            raise ValueError(f'{path.name}: missing or duplicate pool id {pool_id!r}')
        item_ids = set()
        for chat in pool.get('chats') or []:
            chat_msgs = {m['id'] for m in chat.get('messages') or [] if isinstance(m.get('id'), str)}
            for item in chat.get('items') or []:
                iid = item.get('id')
                if not isinstance(iid, str) or not iid or iid in item_ids:
                    raise ValueError(f'{path.name} {pool_id}: missing or duplicate item id {iid!r}')
                if item.get('message') not in chat_msgs:
                    raise ValueError(f'{path.name} {pool_id}/{iid}: unknown message {item.get("message")!r}')
                item_ids.add(iid)
        pools[pool_id] = item_ids

    shared_probes = data.get('shared_probes') or []
    for probe in shared_probes:
        pid = probe.get('id')
        if not isinstance(pid, str) or not pid or pid in seen_probes:
            raise ValueError(f'{path.name}: missing or duplicate shared probe id {pid!r}')
        seen_probes.add(pid)
        if probe.get('kind') not in kinds:
            raise ValueError(f'{path.name} {pid}: unknown kind {probe.get("kind")!r}')
        pool_id = probe.get('pool')
        if pool_id not in pools:
            raise ValueError(f'{path.name} {pid}: unknown pool {pool_id!r}')
        for rel in probe.get('relevant') or []:
            if rel not in pools[pool_id]:
                raise ValueError(f'{path.name} {pid}: unknown pool item {rel!r}')
    return len(recall_probes), len(shared_probes)


def _validate_course_eval(path: Path) -> int:
    data = json.loads(path.read_text(encoding='utf-8'))
    items = data.get('items')
    if not isinstance(items, list) or not items:
        raise ValueError(f'{path.name}: missing items')
    seen = set()
    for item in items:
        iid = item.get('id')
        if not isinstance(iid, str) or not iid or iid in seen:
            raise ValueError(f'{path.name}: missing or duplicate item id {iid!r}')
        seen.add(iid)
        req_rel = item.get('request')
        if not isinstance(req_rel, str) or not req_rel.strip():
            raise ValueError(f'{path.name} {iid}: missing request path')
        optional = bool(item.get('optional', False))
        req_path = path.parent / req_rel
        if req_path.is_file():
            req_data = json.loads(req_path.read_text(encoding='utf-8'))
            if not isinstance(req_data, dict):
                raise ValueError(f'{path.name} {iid}: request file must contain a JSON object')
        elif not optional:
            raise ValueError(f'{path.name} {iid}: request file not found: {req_rel}')
        must_cover = item.get('outline_must_cover')
        if not isinstance(must_cover, list) or (not optional and not must_cover):
            raise ValueError(f'{path.name} {iid}: outline_must_cover must be a non-empty list')
    return len(items)


def _validate_git_review_sets(sets_dir: Path) -> int:
    files = sorted(sets_dir.glob('*.json'))
    if not files:
        raise ValueError(f'{sets_dir}: no git review fixture files found')
    seen_names = set()
    for path in files:
        data = json.loads(path.read_text(encoding='utf-8'))
        name = data.get('name')
        if not isinstance(name, str) or not name.strip() or name in seen_names:
            raise ValueError(f'{path.name}: missing or duplicate set name {name!r}')
        seen_names.add(name)
        for side in ('base', 'head'):
            entries = data.get(side)
            if not isinstance(entries, list):
                raise ValueError(f'{path.name}: {side} must be a file list')
            for entry in entries:
                if not isinstance(entry.get('path'), str) or not entry['path'].strip():
                    raise ValueError(f'{path.name}: {side} file missing path')
                if not isinstance(entry.get('text'), str):
                    raise ValueError(f'{path.name}: {side}/{entry["path"]} missing text')
        if not data['base'] and not data['head']:
            raise ValueError(f'{path.name}: base and head cannot both be empty')
        file_lines = {}
        for side in ('base', 'head'):
            for entry in data[side]:
                count = max(1, len(entry['text'].splitlines()))
                file_lines[entry['path']] = max(file_lines.get(entry['path'], 0), count)
        defects = data.get('defects')
        if not isinstance(defects, list):
            raise ValueError(f'{path.name}: defects must be a list')
        seen_defects = set()
        for defect in defects:
            did = defect.get('id')
            if not isinstance(did, str) or not did.strip() or did in seen_defects:
                raise ValueError(f'{path.name}: missing or duplicate defect id {did!r}')
            seen_defects.add(did)
            dpath = defect.get('path')
            if dpath not in file_lines:
                raise ValueError(f'{path.name} {did}: unknown file path {dpath!r}')
            start, end = defect.get('start'), defect.get('end')
            if (
                not isinstance(start, int)
                or not isinstance(end, int)
                or start < 1
                or end < start
                or end > file_lines[dpath]
            ):
                raise ValueError(f'{path.name} {did}: invalid line range {start}..{end} for {dpath}')
            if not isinstance(defect.get('kind'), str) or not defect['kind'].strip():
                raise ValueError(f'{path.name} {did}: missing defect kind')
    return len(files)


def _validate_shipped_path_recipes(retrieval_dir: Path, repo_root: Path) -> int:
    recipes = sorted(retrieval_dir.glob('shipped-path-recipe-*.json'))
    if not recipes:
        raise ValueError(f'{retrieval_dir}: no shipped-path recipe files found')
    for path in recipes:
        data = json.loads(path.read_text(encoding='utf-8'))
        for field in ('name', 'corpus', 'questions', 'embedding_gguf', 'embedding_model_id'):
            if not isinstance(data.get(field), str) or not data[field].strip():
                raise ValueError(f'{path.name}: missing or blank {field}')
        for ref in ('corpus', 'questions'):
            target = repo_root / data[ref]
            if not target.is_file():
                raise ValueError(f'{path.name}: {ref} path does not exist: {data[ref]}')
        has_server = isinstance(data.get('server'), dict)
        has_cloud = isinstance(data.get('cloud'), dict)
        if has_server == has_cloud:
            raise ValueError(f'{path.name}: must define exactly one of server or cloud')
        if has_server:
            if data['server'].get('thinking') not in ('off', 'as-sent'):
                raise ValueError(f'{path.name}: invalid server.thinking {data["server"].get("thinking")!r}')
        else:
            if data['cloud'].get('provider') not in ('anthropic', 'openai', 'google'):
                raise ValueError(f'{path.name}: invalid cloud.provider {data["cloud"].get("provider")!r}')
    return len(recipes)


def main():
    repo_root = Path(__file__).resolve().parents[3]
    evals_root = repo_root / 'evals'
    root = evals_root / 'retrieval'
    datasets_dir = root / 'datasets'
    datasets = {}
    for path in sorted(datasets_dir.glob('*.json')):
        data = json.loads(path.read_text(encoding="utf-8"))
        if 'documents' in data:
            validate_dataset(data)
            datasets[path.stem] = data
            print(f'{path.name}: {len(data["queries"])} queries validated')
    for path in sorted(datasets_dir.glob('*-answers.json')):
        stem = path.stem.removesuffix('-answers')
        if stem not in datasets:
            raise ValueError(f'No dataset for {path.name}')
        validate_expectations(datasets[stem], json.loads(path.read_text(encoding="utf-8")))
        print(f'{path.name}: answer labels validated')
    # Desktop-path question sets name their corpus; every rubric fact must
    # occur in the documents it expects to be cited.
    for path in sorted(datasets_dir.glob('desktop-path-*.json')):
        questions = json.loads(path.read_text(encoding="utf-8"))
        corpus = json.loads((repo_root / questions['corpus']).read_text(encoding="utf-8"))
        problems = validate_questions(questions, corpus)
        if problems:
            raise ValueError(f'{path.name}: ' + '; '.join(problems))
        print(f'{path.name}: {len(questions["items"])} desktop-path items validated')
    # Terse slices restate a source fixture's queries; each must cover every
    # eligible source query once, in new words.
    for path in sorted(datasets_dir.glob('*-terse.json')):
        report = terse_slice.check(*terse_slice.load(path))
        if report['problems']:
            raise ValueError(f'{path.name}: ' + '; '.join(report['problems']))
        print(f'{path.name}: {report["queries"]} terse queries validated')
    # The course eval's quiz grading sets: rows, bank, recomputed expected grades and frozen hashes.
    for name, problems in course_eval_grading.validate().items():
        if problems:
            raise ValueError(f'{name}: ' + '; '.join(problems))
        print(f'{name}: quiz grading set validated')
    # The tutor eval's synthetic course and its scripted sessions.
    tutor = root.parent / 'tutor'
    course = json.loads((tutor / 'datasets' / 'course-v1.json').read_text(encoding='utf-8'))
    sessions = json.loads((tutor / 'datasets' / 'sessions-v1.json').read_text(encoding='utf-8'))
    problems = tutor_eval.validate_course(course) + tutor_eval.validate_sessions(sessions, course)
    if problems:
        raise ValueError('evals/tutor: ' + '; '.join(problems))
    print(f'evals/tutor: {len(sessions["sessions"])} sessions validated')

    # Explorer codebase Q&A, journals, flashcard study, web sourcing, and voice eval datasets.
    explorer_stats = explorer_eval.validate_dataset(explorer_eval.DEFAULT_DATASET, explorer_eval.DEFAULT_CORPUS)
    print(f'evals/explorer/datasets/tasks-v1.json: {explorer_stats["tasks"]} tasks validated')

    journals_data = journal_eval.validate_dataset(journal_eval.DEFAULT_DATASET)
    print(f'evals/journals/entries-v1.json: {len(journals_data["cases"])} cases validated')

    study_data = flashcard_eval.validate_dataset(flashcard_eval.DEFAULT_DATASET)
    print(f'evals/study/flashcard-sources-v1.json: {len(study_data["sources"])} sources validated')

    sourcing_data = sourcing_eval.load_dataset(sourcing_eval.DEFAULT_DATASET)
    sourcing_problems = sourcing_eval.validate_dataset(sourcing_data)
    if sourcing_problems:
        raise ValueError('evals/sourcing/cases-v1.json: ' + '; '.join(sourcing_problems))
    print(f'evals/sourcing/cases-v1.json: {len(sourcing_data["cases"])} cases validated')

    voice_data = voice_eval.load_dataset(voice_eval.DEFAULT_DATASET)
    voice_problems = voice_eval.validate_dataset(voice_data)
    if voice_problems:
        raise ValueError('evals/voice/cases-v1.json: ' + '; '.join(voice_problems))
    print(
        f'evals/voice/cases-v1.json: {len(voice_data["stt_cases"])} STT and '
        f'{len(voice_data["tts_chunking_cases"])} TTS cases validated'
    )

    claim_pair_count = _validate_claim_pairs(evals_root / 'grounding' / 'datasets' / 'claim-pairs-v1.jsonl')
    print(f'evals/grounding/datasets/claim-pairs-v1.jsonl: {claim_pair_count} claim pairs validated')

    injection_count = _validate_injection_cases(evals_root / 'provenance' / 'datasets' / 'injection-cases-v1.jsonl')
    print(f'evals/provenance/datasets/injection-cases-v1.jsonl: {injection_count} provenance cases validated')

    recall_count, shared_count = _validate_recall_floors(
        evals_root / 'conversation-memory' / 'datasets' / 'recall-floors-v1.json'
    )
    print(
        f'evals/conversation-memory/datasets/recall-floors-v1.json: {recall_count} recall and '
        f'{shared_count} shared probes validated'
    )

    course_eval_count = _validate_course_eval(evals_root / 'courses' / 'datasets' / 'course-eval-v1.json')
    print(f'evals/courses/datasets/course-eval-v1.json: {course_eval_count} course eval items validated')

    git_review_count = _validate_git_review_sets(evals_root / 'git_review' / 'sets')
    print(f'evals/git_review/sets: {git_review_count} review sets validated')

    recipe_count = _validate_shipped_path_recipes(root / 'recipes', repo_root)
    print(f'evals/retrieval/recipes/shipped-path-recipe-*.json: {recipe_count} recipes validated')


if __name__ == '__main__':
    main()
