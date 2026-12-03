#!/usr/bin/env python3
"""Check a same-project MR author against private CLA signatures."""

import csv
import io
import json
import os
import re
import sys
import urllib.error
import urllib.request

API = "https://code.eigin.ai/api/v4"
SIGNATURES = "projects/dev%2Finternal%2Fcla-signatures/repository/files/signatures.csv/raw?ref=main"
MARKER = "<!-- eigin-cla -->"
PHRASE = "I agree to the Eigin Individual CLA v1.0"
GUIDE = "https://docs.eigin.ai/contributing/contributor-agreement.html"
AGREEMENT = "https://docs.eigin.ai/contributing/individual-agreement.html"


class CheckError(Exception):
    """A sanitized, fail-closed checker error."""


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """Prevent credentials from following HTTP redirects."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def request(path, token, body=None):
    """Call the fixed GitLab API without logging private response bodies."""
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(
        f"{API}/{path}", data=data,
        headers={"PRIVATE-TOKEN": token, "Content-Type": "application/json"},
    )
    try:
        with urllib.request.build_opener(NoRedirect()).open(req, timeout=30) as response:
            return response.read().decode("utf-8"), response.headers
    except (urllib.error.URLError, OSError, UnicodeError, ValueError):
        raise CheckError("GitLab request failed.") from None


def decode(text):
    """Decode JSON with a public-safe failure message."""
    try:
        return json.loads(text)
    except (ValueError, TypeError):
        raise CheckError("Invalid GitLab response.") from None


def instructions(author):
    """Return the existing CLA bot comment unchanged."""
    return f"""{MARKER}
Thanks for contributing, @{author}! Before we can merge this, you need to sign our contributor license agreement. You only do this once.

1. Read the [individual agreement]({AGREEMENT}).
2. Reply on this merge request with this exact comment:

   ```text
   {PHRASE}
   ```

A maintainer will then record your signature, confirm here, and rerun the `cla` job. Contributing for a company? [Read this first]({GUIDE}#contributing-for-a-company).

cc @dev"""


def check(env, api=request):
    """Return zero for signed authors, one for unsigned authors; fail closed otherwise."""
    iid, commit, read_token, bot_token = build_metadata(env)
    path = f"projects/2/merge_requests/{iid}"
    author = check_author(decode(api(path, bot_token)[0]), iid, commit)
    ids = signed_users(api(SIGNATURES, read_token)[0])
    username = author["username"]
    if author["id"] in ids:
        print(f"@{username} has signed the contributor agreement.")
        return 0
    print(f"@{username} hasn't signed the contributor agreement yet.")
    print(f"Read {GUIDE}, then comment: {PHRASE}")
    if instructions_posted(api, path, bot_token):
        return 1
    api(f"{path}/notes", bot_token, {"body": instructions(username)})
    print("Posted signing instructions on the merge request.")
    return 1


def build_metadata(env):
    iid = env.get("BUILDKITE_PULL_REQUEST", "")
    commit = env.get("BUILDKITE_COMMIT", "")
    if not re.fullmatch(r"[1-9][0-9]*", iid) or not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise CheckError("Invalid MR build metadata.")
    read_token = env.get("CLA_READ_TOKEN", "")
    bot_token = env.get("CLA_BOT_TOKEN", "")
    if not read_token or not bot_token:
        raise CheckError("CLA credentials are missing.")
    return iid, commit, read_token, bot_token


def check_author(mr, iid, commit):
    if not matches_build(mr, iid, commit):
        raise CheckError("MR identity or head does not match this build.")
    author = mr.get("author")
    if not isinstance(author, dict) or not valid_author_id(author.get("id")):
        raise CheckError("Invalid MR author.")
    username = author.get("username")
    if not isinstance(username, str) or not re.fullmatch(r"[A-Za-z0-9_.-]+", username):
        raise CheckError("Invalid MR author.")
    return author


def matches_build(mr, iid, commit):
    expected = {
        "iid": int(iid), "source_project_id": 2, "target_project_id": 2,
        "sha": commit, "state": "opened",
    }
    return isinstance(mr, dict) and all(mr.get(key) == value for key, value in expected.items())


def valid_author_id(value):
    return type(value) is int and value > 0


def signed_users(text):
    try:
        rows = list(csv.reader(io.StringIO(text), strict=True))
    except csv.Error:
        raise CheckError("Invalid signature file.") from None
    if not rows or len(rows[0]) < 2:
        raise CheckError("Invalid signature file.")
    return [signature_id(row, len(rows[0])) for row in rows[1:] if row]


def signature_id(row, width):
    if len(row) != width or not re.fullmatch(r"[1-9][0-9]*", row[0]):
        raise CheckError("Invalid signature file.")
    return int(row[0])


def instructions_posted(api, path, bot_token):
    page = 1
    for _ in range(100):
        text, headers = api(f"{path}/notes?per_page=100&page={page}", bot_token)
        notes = note_bodies(decode(text))
        if any(MARKER in body for body in notes):
            return True
        following = next_page(headers, page)
        if following is None:
            break
        page = following
    else:
        raise CheckError("MR notes pagination limit reached.")
    return False


def note_bodies(notes):
    if not isinstance(notes, list):
        raise CheckError("Invalid MR notes response.")
    return [note_body(note) for note in notes]


def note_body(note):
    if not isinstance(note, dict) or not isinstance(note.get("body"), str):
        raise CheckError("Invalid MR notes response.")
    return note["body"]


def next_page(headers, page):
    following = headers.get("X-Next-Page", "")
    if not following:
        return None
    if not re.fullmatch(r"[1-9][0-9]*", following) or int(following) <= page:
        raise CheckError("Invalid MR notes pagination.")
    return int(following)


def main():
    """Run with sanitized diagnostics and no private API response logging."""
    try:
        return check(os.environ)
    except CheckError as error:
        print(str(error), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
