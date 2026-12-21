#!/usr/bin/env python3
"""CI watcher: waits for GitHub Actions checks of a commit; on failure
downloads the run logs and prints an extracted error summary.

Usage:
    python tools/ci_watch.py [commit_sha]   # sha defaults to latest run on main

Token: env GH_TOKEN, or file C:\\Users\\vkmot\\Documents\\.roy_ci_token
Exit codes: 0 = green, 1 = failed, 2 = config error, 3 = timeout.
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

REPO = os.environ.get("ROY_REPO", "VKmoto/hive")
POLL_SECONDS = 30
TIMEOUT_SECONDS = 30 * 60

ANSI_RE = re.compile(r"\x1b\[[0-9;]*m")


def ssl_context():
    """TLS context with the CA bundle that includes Windows/proxy roots.

    The local MITM proxy's root certificate lives in the Windows store but
    not in Python's bundled CA file, so urllib verification fails without it.
    """
    bundle = os.environ.get(
        "ROY_CA_BUNDLE", r"C:\Users\vkmot\Documents\.roy_ca_bundle.pem"
    )
    if os.path.exists(bundle):
        return ssl.create_default_context(cafile=bundle)
    return ssl.create_default_context()


SSL_CONTEXT = ssl_context()
ERROR_PATTERNS = re.compile(
    r"error\[E\d+\]|##\[error\]|FAILED|Unresolved reference|panicked at|"
    r"test result: FAILED|error: could not compile|What went wrong|"
    r"error: the variable|unused dependency"
)


def gh(token, url):
    req = urllib.request.Request(
        url,
        headers={
            "Authorization": "Bearer " + token,
            "Accept": "application/vnd.github+json",
            "User-Agent": "roy-ci-watch",
        },
    )
    # Retry on transient network errors (timeouts, resets, 5xx) so a single
    # flaky GitHub API call does not abort the watcher.
    last_error = None
    for attempt in range(5):
        try:
            with urllib.request.urlopen(req, timeout=30, context=SSL_CONTEXT) as resp:
                return resp.read()
        except urllib.error.URLError as e:
            reason = getattr(e, "reason", None)
            if isinstance(reason, ssl.SSLCertVerificationError):
                print(
                    "ERROR: TLS certificate verification failed. The CA bundle "
                    r"(ROY_CA_BUNDLE, default C:\Users\vkmot\Documents\.roy_ca_bundle.pem) "
                    "may be missing or stale. Rebuild it from the Windows root store."
                )
                sys.exit(2)
            last_error = e
        except TimeoutError as e:
            last_error = e
        except OSError as e:
            last_error = e
        time.sleep(min(2 ** attempt, 16))
    raise RuntimeError("GitHub API unreachable after retries: " + str(last_error))


def get_token():
    token = os.environ.get("GH_TOKEN", "").strip()
    if token:
        return token
    path = r"C:\Users\vkmot\Documents\.roy_ci_token"
    if os.path.exists(path):
        with open(path, "r", encoding="utf-8") as f:
            return f.read().strip()
    print("ERROR: no GitHub token. Set GH_TOKEN or create " + path)
    sys.exit(2)


def check_runs(token, sha):
    data = gh(
        token,
        "https://api.github.com/repos/" + REPO + "/commits/" + sha + "/check-runs?per_page=50",
    )
    return json.loads(data)["check_runs"]


def find_run_id(token, sha):
    data = gh(
        token,
        "https://api.github.com/repos/" + REPO + "/actions/runs?head_sha=" + sha + "&per_page=5",
    )
    runs = json.loads(data)["workflow_runs"]
    return runs[0]["id"] if runs else None


def download_logs(token, run_id):
    return gh(
        token,
        "https://api.github.com/repos/" + REPO + "/actions/runs/" + str(run_id) + "/logs",
    )


def summarize_logs(zip_bytes):
    out = []
    with zipfile.ZipFile(io.BytesIO(zip_bytes)) as zf:
        for name in zf.namelist():
            if not name.endswith(".txt"):
                continue
            content = zf.read(name).decode("utf-8", "replace")
            hits = []
            for raw in content.splitlines():
                line = ANSI_RE.sub("", raw)
                if ERROR_PATTERNS.search(line):
                    hits.append(line.strip())
            if hits:
                out.append("### " + name)
                out.extend(hits[:15])
    return out


def main():
    token = get_token()
    sha = sys.argv[1] if len(sys.argv) > 1 else None
    if not sha:
        data = gh(
            token,
            "https://api.github.com/repos/" + REPO + "/actions/runs?branch=main&per_page=1",
        )
        runs = json.loads(data)["workflow_runs"]
        if not runs:
            print("ERROR: no runs on main")
            sys.exit(2)
        sha = runs[0]["head_sha"]
    print("watching " + REPO + "@" + sha)

    deadline = time.time() + TIMEOUT_SECONDS
    while True:
        checks = check_runs(token, sha)
        pending = [c for c in checks if c["status"] != "completed"]
        if checks and not pending:
            failed = [c for c in checks if c["conclusion"] == "failure"]
            for c in checks:
                print("check: " + c["name"] + " -> " + str(c["conclusion"]))
            if failed:
                run_id = find_run_id(token, sha)
                if run_id:
                    print("downloading logs for run " + str(run_id))
                    try:
                        logs = download_logs(token, run_id)
                        for line in summarize_logs(logs):
                            print(line)
                    except urllib.error.URLError as e:
                        print("log download failed: " + str(e))
                print("CI FAILED")
                sys.exit(1)
            print("CI GREEN")
            sys.exit(0)
        if time.time() > deadline:
            statuses = ", ".join(c["name"] + "=" + c["status"] for c in checks)
            print("TIMEOUT after " + str(TIMEOUT_SECONDS) + "s; statuses: " + (statuses or "no checks yet"))
            sys.exit(3)
        time.sleep(POLL_SECONDS)


if __name__ == "__main__":
    main()