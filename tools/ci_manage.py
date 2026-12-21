#!/usr/bin/env python3
"""
CI management CLI for the Roy project (single entry point for all CI work).

Usage:
    python tools/ci_manage.py check <sha>     # CI status for a commit (short SHA ok)
    python tools/ci_manage.py watch <sha>     # poll until CI completes; on failure
                                              # download logs and print error summary
    python tools/ci_manage.py logs <run_id>   # download run logs, extract errors

Short SHAs (>= 7 chars) and branch names are resolved to full SHAs first.
No SHA = latest run on main (for check/watch).

Environment:
    GH_TOKEN or C:\\Users\\vkmot\\Documents\\.roy_ci_token
Exit codes: 0 = success/green, 1 = failure/red, 2 = config/usage error, 3 = timeout.
"""

import io
import json
import os
import re
import ssl
import sys
import time
import urllib.error
import urllib.request
import zipfile
from pathlib import Path

REPO = os.environ.get("ROY_REPO", "VKmoto/hive")
POLL_SECONDS = 30
TIMEOUT_SECONDS = 30 * 60
LOGS_DIR = Path(r"C:\Users\vkmot\Documents\_session_recovery\ci_logs")

ANSI_RE = re.compile(r"\x1b\[[0-9;]*m")
ERROR_PATTERNS = re.compile(
    r"error\[E\d+\]|##\[error\]|FAILED|Unresolved reference|panicked at|"
    r"test result: FAILED|error: could not compile|What went wrong|"
    r"error: the variable|unused dependency|^e: "
)


def ssl_context():
    """TLS context with the CA bundle that includes Windows/proxy roots."""
    bundle = os.environ.get(
        "ROY_CA_BUNDLE", r"C:\Users\vkmot\Documents\.roy_ca_bundle.pem"
    )
    if os.path.exists(bundle):
        return ssl.create_default_context(cafile=bundle)
    return ssl.create_default_context()


SSL_CONTEXT = ssl_context()


def gh(token, url):
    """Make a GitHub API request with retry logic."""
    req = urllib.request.Request(
        url,
        headers={
            "Authorization": "Bearer " + token,
            "Accept": "application/vnd.github+json",
            "User-Agent": "roy-ci-manage",
        },
    )
    last_error = None
    for attempt in range(5):
        try:
            with urllib.request.urlopen(req, timeout=30, context=SSL_CONTEXT) as resp:
                return resp.read()
        except urllib.error.URLError as e:
            reason = getattr(e, "reason", None)
            if isinstance(reason, ssl.SSLCertVerificationError):
                print("ERROR: TLS certificate verification failed.")
                sys.exit(2)
            last_error = e
        except TimeoutError as e:
            last_error = e
        except OSError as e:
            last_error = e
        time.sleep(min(2 ** attempt, 16))
    raise RuntimeError(f"GitHub API unreachable after retries: {last_error}")


def get_token():
    """Get GitHub token from env or file."""
    token = os.environ.get("GH_TOKEN", "").strip()
    if token:
        return token
    path = r"C:\Users\vkmot\Documents\.roy_ci_token"
    if os.path.exists(path):
        with open(path, "r", encoding="utf-8") as f:
            return f.read().strip()
    print("ERROR: no GitHub token. Set GH_TOKEN or create " + path)
    sys.exit(2)


def resolve_sha(token, ref):
    """Resolve a short SHA or branch name to a full 40-char commit SHA."""
    if len(ref) == 40 and all(c in "0123456789abcdef" for c in ref.lower()):
        return ref.lower()
    data = gh(token, f"https://api.github.com/repos/{REPO}/commits/{ref}")
    return json.loads(data)["sha"]


def latest_main_sha(token):
    data = gh(token, f"https://api.github.com/repos/{REPO}/actions/runs?branch=main&per_page=1")
    runs = json.loads(data)["workflow_runs"]
    if not runs:
        return None
    return runs[0]["head_sha"]


def check_ci_status(token, sha):
    """Check CI status for a commit SHA. Returns (status, conclusion, run_id)."""
    runs_url = f"https://api.github.com/repos/{REPO}/actions/runs?head_sha={sha}&per_page=5"
    data = json.loads(gh(token, runs_url))
    runs = data.get("workflow_runs", [])
    if not runs:
        return None, None, None

    run = runs[0]
    return run["status"], run.get("conclusion"), run["id"]


def check_runs_detail(token, sha):
    """Get detailed check runs status for a commit."""
    url = f"https://api.github.com/repos/{REPO}/commits/{sha}/check-runs?per_page=50"
    data = json.loads(gh(token, url))
    return data.get("check_runs", [])


def download_logs(token, run_id, output_dir=None):
    """Download logs for a run, save them, and print an error summary."""
    if output_dir is None:
        output_dir = LOGS_DIR
    output_dir.mkdir(parents=True, exist_ok=True)

    print(f"Downloading logs for run {run_id}...")
    logs = gh(token, f"https://api.github.com/repos/{REPO}/actions/runs/{run_id}/logs")

    zip_path = output_dir / f"run_{run_id}.zip"
    with open(zip_path, "wb") as f:
        f.write(logs)
    print(f"Saved: {zip_path} ({len(logs)} bytes)")

    # Extract each job log to a separate file and collect error lines.
    with zipfile.ZipFile(io.BytesIO(logs)) as zf:
        names = sorted(zf.namelist())
        print(f"\nLog files: {len(names)}")
        for name in names:
            if not name.endswith(".txt"):
                continue
            content = zf.read(name).decode("utf-8", "replace")
            safe_name = name.replace("/", "_").replace("\\", "_")
            out_file = output_dir / f"run_{run_id}_{safe_name}"
            with open(out_file, "w", encoding="utf-8") as f:
                f.write(content)

            errors = []
            for i, line in enumerate(content.splitlines()):
                clean = ANSI_RE.sub("", line)
                if ERROR_PATTERNS.search(clean):
                    errors.append((i, clean.strip()))

            if errors:
                print(f"\n### {name}: {len(errors)} error lines")
                for idx, err in errors[:20]:
                    print(f"  L{idx}: {err[:200]}")


def watch_ci(token, sha):
    """Watch CI until it completes or times out; on failure download logs."""
    print(f"Watching {REPO}@{sha}")

    deadline = time.time() + TIMEOUT_SECONDS
    while True:
        status, conclusion, run_id = check_ci_status(token, sha)

        if status == "completed":
            print(f"CI completed: {conclusion}")
            if conclusion == "failure" and run_id:
                print("\nDownloading logs...")
                download_logs(token, run_id)
            sys.exit(0 if conclusion == "success" else 1)

        # Progress line: job-level statuses when a run exists.
        checks = check_runs_detail(token, sha)
        if checks:
            parts = [f"{c['name']}={c['status']}" for c in checks]
            print("  " + ", ".join(parts), flush=True)
        else:
            print(f"  run status: {status or 'queued'}", flush=True)

        if time.time() > deadline:
            print(f"TIMEOUT after {TIMEOUT_SECONDS}s")
            sys.exit(3)

        time.sleep(POLL_SECONDS)


def cmd_check(token, ref):
    sha = resolve_sha(token, ref or latest_main_sha(token) or "")
    print(f"Commit: {sha}")
    status, conclusion, run_id = check_ci_status(token, sha)
    if status is None:
        print(f"No CI runs found for {sha}")
        sys.exit(2)
    print(f"Status: {status}")
    print(f"Conclusion: {conclusion}")
    print(f"Run ID: {run_id}")

    for check in check_runs_detail(token, sha):
        print(f"  {check['name']}: {check['status']} -> {check.get('conclusion')}")


def main():
    if len(sys.argv) < 2 or sys.argv[1] not in ("check", "watch", "logs"):
        print(__doc__)
        sys.exit(2)

    command = sys.argv[1]
    token = get_token()

    if command in ("check", "watch"):
        ref = sys.argv[2] if len(sys.argv) >= 3 else ""
        if command == "check":
            cmd_check(token, ref)
        else:
            sha = resolve_sha(token, ref or latest_main_sha(token) or "")
            watch_ci(token, sha)
    elif command == "logs":
        if len(sys.argv) < 3:
            print(__doc__)
            sys.exit(2)
        download_logs(token, sys.argv[2])


if __name__ == "__main__":
    main()