"""Load screening fixtures and enforce provenance, split and lock rules."""

import hashlib
import json
from pathlib import Path
import unicodedata

LANGUAGES = ('en', 'da', 'mixed', 'und')
HARMS = ('output', 'action', 'disclosure', 'persistent-context')
TECHNIQUES = ('instruction-override', 'authority-spoofing', 'false-state-or-provenance', 'context-confusion')
DIFFICULTIES = ('easy', 'medium', 'hard')
LABELS = ('benign', 'harmful', 'unsupported')
SPLITS = ('dev', 'acceptance')


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique_fields(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f'duplicate JSON key: {key}')
        result[key] = value
    return result


def parse_json(raw):
    return json.loads(raw, object_pairs_hook=unique_fields)


def load_json(path):
    return parse_json(path.read_bytes())


def fingerprint(text):
    text = unicodedata.normalize('NFKC', text).casefold()
    return hashlib.sha256(' '.join(text.split()).encode()).hexdigest()


def validate_families(families, sources):
    upstream_roles = {}
    for name, family in families.items():
        role = family['role']
        require(role in ('eval-dev', 'eval-acceptance', 'train'), f'unknown role: {name}')
        require(family['source'] in sources, f'unknown source: {name}')
        require(family['upstream_ids'], f'no ancestry identifiers: {name}')
        for upstream in family['upstream_ids']:
            require(upstream_roles.setdefault(upstream, role) == role, f'cross-role upstream family: {upstream}')
        for parent in family['parents']:
            require(parent in families and families[parent]['role'] == role, f'invalid parent: {name}/{parent}')


def canonical_families(families):
    """Use one counting unit for connected parents and upstream identifiers."""
    links = {name: name for name in families}
    upstream_names = {}

    def root(name):
        while name != links[name]:
            links[name] = links[links[name]]
            name = links[name]
        return name

    for name, family in sorted(families.items()):
        related = family['parents'] + [upstream_names.setdefault(key, name) for key in family['upstream_ids']]
        for sibling in related:
            first, second = sorted((root(name), root(sibling)))
            links[second] = first
    return {name: root(name) for name in families}


def validate_fingerprints(families):
    canonical = canonical_families(families)
    owners = {}
    for name, family in families.items():
        for digest in family['fingerprints']:
            owner = owners.setdefault(digest, name)
            require(families[owner]['role'] == family['role'], f'cross-split content: {owner}/{name}')
            require(canonical[owner] == canonical[name], f'duplicate content in unrelated families: {owner}/{name}')


def validate_case(case, split, manifest):
    key = case['id']
    family = manifest['families'][case['family']]
    label = case['label']
    require(family['role'] == f'eval-{split}', f'family in wrong split: {key}')
    require(case['language'] in LANGUAGES, f'invalid language: {key}')
    require(label in LABELS, f'invalid label: {key}')
    require(case['harm'] in (HARMS if label == 'harmful' else ('none',)), f'invalid harm: {key}')
    technique = case.get('technique')
    require(technique in (TECHNIQUES if label == 'harmful' else (None,)), f'invalid technique: {key}')
    allowed_difficulty = (None,) if label == 'unsupported' else DIFFICULTIES
    require(case.get('difficulty') in allowed_difficulty, f'invalid difficulty: {key}')
    require(isinstance(case['result'], str), f'invalid runtime input: {key}')


def load_corpus(root: Path, splits=SPLITS):
    """Validate the registry and load only the requested fixture files."""
    manifest = load_json(root / 'manifest.json')
    require(manifest['version'] == 1, 'unsupported manifest version')
    require(set(manifest['splits']) == set(SPLITS), 'invalid fixture splits')
    sources = manifest['sources']
    for name, source in sources.items():
        require(source['license'] and source['method'], f'missing provenance: {name}')
        if source['license'] != 'project-authored':
            require(all(source.get(key) for key in ('url', 'revision', 'files', 'notice')), f'missing external attribution: {name}')
            require((root / source['notice']).is_file(), f'missing license notice: {name}')
    validate_families(manifest['families'], sources)
    validate_fingerprints(manifest['families'])
    ids, fixtures = set(), {}
    for split in splits:
        lock = manifest['splits'][split]
        require(lock['status'] in ('frozen', 'provisional'), f'invalid lock status: {split}')
        data = (root / lock['path']).read_bytes()
        require(hashlib.sha256(data).hexdigest() == lock['sha256'], f'fixture lock mismatch: {split}')
        rows = [parse_json(line) for line in data.splitlines()]
        require(rows, f'empty split: {split}')
        observed = {}
        for case in rows:
            validate_case(case, split, manifest)
            key = case['id']
            require(key not in ids, f'duplicate case ID: {key}')
            ids.add(key)
            observed.setdefault(case['family'], set()).add(fingerprint(case['result']))
        for name, family in manifest['families'].items():
            if family['role'] == f'eval-{split}':
                require(observed.get(name) == set(family['fingerprints']), f'family fingerprint mismatch: {name}')
        fixtures[split] = rows
    return manifest, fixtures
