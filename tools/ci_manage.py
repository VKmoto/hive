#!/usr/bin/env python3
"""
CI management CLI for the Roy project (single entry point for all CI work).

Usage:
    python tools/ci_manage.py check <sha>       # CI status for a commit (short SHA ok)
    python tools/ci_manage.py watch <sha>       # poll until CI completes; on failure
                                                 # download logs and print error summary
    python tools/ci_manage.py logs <run_id>     # download run logs, extract errors
    python tools/ci_manage.py rerun <run_id>    # re-run only failed jobs of a run
    python tools/ci_manage.py rerun-all <run_id># re-run the whole run
    python tools/ci_manage.py artifacts <run_id># list artifacts, download them
    python tools/ci_manage.py rerun-latest      # re-run failed jobs of latest main run

Options:
    --json          machine-readable output (status/summary as JSON)
    --no-download   (logs/rerun) skip downloading log archives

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
ARTIFACTS_DIR = LOGS_DIR / "artifacts"

ANSI_RE = re.compile(r"\x1b\[[0-9;]*m")

# High-confidence error lines: real compile/test failures.
ERROR_PATTERNS = re.compile(
    r"error\[E\d+\]|##\[error\]|error: could not compile|error: the variable|"
    r"Unresolved reference|panicked at|test result: FAILED|"
    r"^e: |What went wrong|no matching package|failed to select a version|"
    r"cannot find (function|value|type)|mismatched types|expected .* found"
)
# Lower-confidence markers (task failures, exit codes) — shown only when no
# high-confidence errors are present, to reduce false positives.
SUSPECT_PATTERNS = re.compile(
    r"\bFAILED\b|Process completed with exit code|BUILD FAILED|"
    r"^FAILED|unused dependency|warning:"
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


class _NoAuthRedirect(urllib.request.HTTPRedirectHandler):
    """Redirect handler that drops the Authorization header on redirect.

    The artifact zip endpoint redirects to Azure Blob Storage, which rejects
    the GitHub PAT with 401 if the Authorization header is forwarded. The
    redirect URL is already time-limited and signed, so no auth is needed.
    """

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return urllib.request.Request(newurl, method="GET")


_opener = urllib.request.build_opener(
    _NoAuthRedirect, urllib.request.HTTPSHandler(context=SSL_CONTEXT)
)


def gh(token, url, method="GET", data=None):
    """Make a GitHub API request with retry logic. Supports GET/POST.

    Uses a shared opener whose redirect handler strips the Authorization
    header when a request is redirected off api.github.com (e.g. artifact
    downloads to Azure Blob Storage).
    """
    body = None
    headers = {
        "Authorization": "Bearer " + token,
        "Accept": "application/vnd.github+json",
        "User-Agent": "roy-ci-manage",
    }
    if data is not None:
        body = json.dumps(data).encode("utf-8")
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(url, headers=headers, data=body, method=method)
    last_error = None
    for attempt in range(5):
        try:
            with _opener.open(req, timeout=30) as resp:
                return resp.read()
        except urllib.error.HTTPError as e:
            # Surface API errors (403/404/422) instead of retrying blindly.
            detail = e.read().decode("utf-8", "replace")
            if e.code in (401, 403, 404, 422):
                raise RuntimeError(f"GitHub API {e.code}: {detail[:300]}") from e
            last_error = e
        except urllib.error.URLError as e:
            reason = getattr(e, "reason", None)
            if isinstance(reason, ssl.SSLCertVerificationError):
                print("ERROR: TLS certificate verification failed.")
                sys.exit(2)
            last_error = e
        except (TimeoutError, OSError) as e:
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


def latest_main_run(token):
    """Return (sha, run_id, status) of the latest run on main."""
    data = gh(token, f"https://api.github.com/repos/{REPO}/actions/runs?branch=main&per_page=1")
    runs = json.loads(data)["workflow_runs"]
    if not runs:
        return None, None, None
    run = runs[0]
    return run["head_sha"], run["id"], run.get("status")


def latest_main_sha(token):
    sha, _, _ = latest_main_run(token)
    return sha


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
    data = gh(token, url)
    return json.loads(data).get("check_runs", [])


def classify_log(content):
    """Split a log into high-confidence errors and lower-confidence suspects."""
    errors, suspects = [], []
    for i, line in enumerate(content.splitlines()):
        clean = ANSI_RE.sub("", line)
        if ERROR_PATTERNS.search(clean):
            errors.append((i, clean.strip()))
        elif SUSPECT_PATTERNS.search(clean):
            suspects.append((i, clean.strip()))
    return errors, suspects


def download_logs(token, run_id, output_dir=None, do_download=True):
    """Download logs for a run, save them, and print an error summary.

    Returns a dict with run_id, zip_path, and per-file error/suspect counts.
    """
    if output_dir is None:
        output_dir = LOGS_DIR
    output_dir.mkdir(parents=True, exist_ok=True)

    result = {"run_id": run_id, "files": []}

    if not do_download:
        result["skipped_download"] = True
        return result

    print(f"Downloading logs for run {run_id}...")
    logs = gh(token, f"https://api.github.com/repos/{REPO}/actions/runs/{run_id}/logs")

    zip_path = output_dir / f"run_{run_id}.zip"
    with open(zip_path, "wb") as f:
        f.write(logs)
    result["zip_path"] = str(zip_path)
    print(f"Saved: {zip_path} ({len(logs)} bytes)")

    with zipfile.ZipFile(io.BytesIO(logs)) as zf:
        names = sorted(zf.namelist())
        result["log_file_count"] = len(names)
        print(f"\nLog files: {len(names)}")
        for name in names:
            if not name.endswith(".txt"):
                continue
            content = zf.read(name).decode("utf-8", "replace")
            safe_name = name.replace("/", "_").replace("\\", "_")
            out_file = output_dir / f"run_{run_id}_{safe_name}"
            with open(out_file, "w", encoding="utf-8") as f:
                f.write(content)

            errors, suspects = classify_log(content)
            entry = {"name": name, "errors": len(errors), "suspects": len(suspects)}
            result["files"].append(entry)

            if errors:
                print(f"\n### {name}: {len(errors)} error lines")
                for idx, err in errors[:20]:
                    print(f"  L{idx}: {err[:200]}")
            elif suspects:
                # Only show suspects when there are no high-confidence errors.
                print(f"\n### {name}: {len(suspects)} suspect lines (no hard errors)")
                for idx, err in suspects[:10]:
                    print(f"  L{idx}: {err[:200]}")

    return result


def watch_ci(token, sha, as_json=False, do_download=True):
    """Watch CI until it completes or times out; on failure download logs."""
    if not as_json:
        print(f"Watching {REPO}@{sha}", flush=True)

    deadline = time.time() + TIMEOUT_SECONDS
    while True:
        status, conclusion, run_id = check_ci_status(token, sha)

        if status == "completed":
            if as_json:
                payload = {
                    "sha": sha,
                    "status": status,
                    "conclusion": conclusion,
                    "run_id": run_id,
                }
                if conclusion == "failure" and run_id:
                    payload["logs"] = download_logs(
                        token, run_id, do_download=do_download
                    )
                print(json.dumps(payload, indent=2))
            else:
                print(f"CI completed: {conclusion}")
                if conclusion == "failure" and run_id:
                    print("\nDownloading logs...")
                    download_logs(token, run_id, do_download=do_download)
            sys.exit(0 if conclusion == "success" else 1)

        checks = check_runs_detail(token, sha)
        if as_json:
            # In JSON mode, only emit progress to stderr to keep stdout clean.
            parts = [f"{c['name']}={c['status']}" for c in checks]
            print("  " + (", ".join(parts) if parts else f"run status: {status or 'queued'}"),
                  file=sys.stderr, flush=True)
        else:
            if checks:
                parts = [f"{c['name']}={c['status']}" for c in checks]
                print("  " + ", ".join(parts), flush=True)
            else:
                print(f"  run status: {status or 'queued'}", flush=True)

        if time.time() > deadline:
            print(f"TIMEOUT after {TIMEOUT_SECONDS}s")
            sys.exit(3)

        time.sleep(POLL_SECONDS)


def cmd_check(token, ref, as_json=False):
    sha = resolve_sha(token, ref or latest_main_sha(token) or "")
    status, conclusion, run_id = check_ci_status(token, sha)
    checks = check_runs_detail(token, sha)

    if as_json:
        print(json.dumps({
            "sha": sha,
            "status": status,
            "conclusion": conclusion,
            "run_id": run_id,
            "checks": [
                {"name": c["name"], "status": c["status"],
                 "conclusion": c.get("conclusion")}
                for c in checks
            ],
        }, indent=2))
        return

    print(f"Commit: {sha}")
    if status is None:
        print(f"No CI runs found for {sha}")
        sys.exit(2)
    print(f"Status: {status}")
    print(f"Conclusion: {conclusion}")
    print(f"Run ID: {run_id}")

    for check in checks:
        print(f"  {check['name']}: {check['status']} -> {check.get('conclusion')}")


def cmd_rerun(token, run_id, all_jobs=False, as_json=False):
    """Re-run a workflow run. all_jobs=False -> only failed jobs."""
    endpoint = "rerun" if all_jobs else "rerun-failed-jobs"
    url = f"https://api.github.com/repos/{REPO}/actions/runs/{run_id}/{endpoint}"
    try:
        gh(token, url, method="POST", data={})
    except RuntimeError as e:
        print(f"ERROR: rerun failed — {e}")
        sys.exit(2)

    if as_json:
        print(json.dumps({
            "run_id": run_id,
            "endpoint": endpoint,
            "requested": True,
        }, indent=2))
    else:
        scope = "all jobs" if all_jobs else "failed jobs"
        print(f"Requested re-run of {scope} for run {run_id}.")
        print("Poll with: python tools/ci_manage.py check <sha>")


def cmd_artifacts(token, run_id, as_json=False):
    """List and download artifacts for a run."""
    url = f"https://api.github.com/repos/{REPO}/actions/runs/{run_id}/artifacts"
    data = json.loads(gh(token, url))
    artifacts = data.get("artifacts", [])

    if as_json:
        print(json.dumps({
            "run_id": run_id,
            "artifacts": [
                {"id": a["id"], "name": a["name"], "size": a.get("size_in_bytes"),
                 "expired": a.get("expired"), "download_url": a["archive_download_url"]}
                for a in artifacts
            ],
        }, indent=2))
        return

    if not artifacts:
        print(f"No artifacts for run {run_id}.")
        return

    ARTIFACTS_DIR.mkdir(parents=True, exist_ok=True)
    print(f"Artifacts for run {run_id}:")
    for a in artifacts:
        print(f"  {a['name']} (id={a['id']}, {a.get('size_in_bytes', '?')} bytes"
              f"{', EXPIRED' if a.get('expired') else ''})")

    for a in artifacts:
        if a.get("expired"):
            print(f"  Skipping expired artifact: {a['name']}")
            continue
        print(f"  Downloading {a['name']}...")
        # Use the GitHub API zip endpoint (not archive_download_url): it
        # authenticates with the PAT and redirects to a signed storage URL.
        # archive_download_url points at Azure Blob Storage, which rejects
        # the Authorization header with 401.
        blob = gh(token, f"https://api.github.com/repos/{REPO}/actions/artifacts/{a['id']}/zip")
        out_file = ARTIFACTS_DIR / f"run_{run_id}_{a['name']}.zip"
        with open(out_file, "wb") as f:
            f.write(blob)
        print(f"  Saved: {out_file} ({len(blob)} bytes)")


def main():
    args = sys.argv[1:]
    as_json = "--json" in args
    no_download = "--no-download" in args
    args = [a for a in args if a not in ("--json", "--no-download")]

    if not args or args[0] not in (
        "check", "watch", "logs", "rerun", "rerun-all", "artifacts", "rerun-latest",
    ):
        print(__doc__)
        sys.exit(2)

    command = args[0]
    token = get_token()

    if command == "check":
        ref = args[1] if len(args) >= 2 else ""
        cmd_check(token, ref, as_json=as_json)
    elif command == "watch":
        ref = args[1] if len(args) >= 2 else ""
        sha = resolve_sha(token, ref or latest_main_sha(token) or "")
        watch_ci(token, sha, as_json=as_json, do_download=not no_download)
    elif command == "logs":
        if len(args) < 2:
            print(__doc__)
            sys.exit(2)
        download_logs(token, args[1], do_download=not no_download)
    elif command in ("rerun", "rerun-all"):
        if len(args) < 2:
            print(__doc__)
            sys.exit(2)
        cmd_rerun(token, args[1], all_jobs=(command == "rerun-all"), as_json=as_json)
    elif command == "rerun-latest":
        _, run_id, _ = latest_main_run(token)
        if run_id is None:
            print("ERROR: no runs found on main.")
            sys.exit(2)
        cmd_rerun(token, run_id, all_jobs=False, as_json=as_json)
    elif command == "artifacts":
        if len(args) < 2:
            print(__doc__)
            sys.exit(2)
        cmd_artifacts(token, args[1], as_json=as_json)


if __name__ == "__main__":
    main()