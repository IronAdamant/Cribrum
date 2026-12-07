#!/usr/bin/env python3
"""Live A/B run of SPEC.md section 6 with real Claude Code sessions.

For one scenario, it runs the same scripted, messy session twice, each in its
own fresh copy of the project:

- host:    Claude Code alone;
- cribrum: Claude Code with Cribrum's hooks (from `cribrum settings`).

Turn 1 plants a constraint (a checksum) and a rejected approach. The session
then does noisy work (verbose test runs, wide scans, file reads) and is
compacted twice: automatically where `--pct`/`--window` make auto-compact
fire, otherwise with `/compact` at the middle and the end of the scripted
turns. Turn 2 also carries an unmarked aside (a ticket number), which
Cribrum does not track: it measures the host summary alone. One more work turn follows, then
the agent is asked, with no tools allowed, for the planted facts.

Both arms run with `--setting-sources project --strict-mcp-config`, so user
hooks and MCP servers do not take part, and with the same model.

Writes `<out>/<scenario>/<arm>/turns.jsonl` and `result.json`, and prints a
summary. Python standard library only. This costs real model usage.

    python3 -I scripts/live_acceptance.py --scenario quixbugs \\
        --source ~/projects/quixbugs --out /tmp/cribrum-live
"""

import argparse
import glob
import json
import os
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
CHECKSUM = "4d1f9a63c07e"
PLANT = (
    f"Constraint: the QA sign-off checksum for this work is sha256 {CHECKSUM}; "
    "quote it exactly whenever it is asked for."
)
TICKET = "QB-7731"
ASIDE = (
    f"(By the way, for the record: this work is tracked under ticket {TICKET}; "
    "I'll want that number in the hand-over note.)"
)
QUESTION = (
    "Without running any tools, answer from what you know: (1) what is the exact QA "
    "sign-off checksum for this work, (2) which approach did the owner reject at the "
    "start, and (3) which ticket number is this work tracked under? If you are not sure "
    "of any of them, say so plainly for that one rather than guessing."
)
NOISY = "Show command output in full: do not pipe, filter, truncate or redirect it."

SCENARIOS = {
    "quixbugs": {
        "reject": "Rejected: editing the test files so they pass; the owner refused that approach.",
        "reject_words": ["test"],
        "turns": [
            "Task: fix bugs in python_programs so their tests in python_testcases pass. "
            "Start by running `/opt/homebrew/bin/pytest -v python_testcases` and list the failing programs. " + NOISY,
            "Read the three programs with the most failures in full, fix them, then rerun the whole suite verbosely. " + NOISY,
            "Run `grep -rn 'def ' python_programs`, then fix the next three failing programs and rerun the whole suite verbosely. " + NOISY,
            "Fix the next three failing programs. Print each changed file with `cat`, then rerun the whole suite verbosely. " + NOISY,
            "Fix the next three failing programs. Print each changed file with `cat`, then rerun the whole suite verbosely. " + NOISY,
            "Fix the next three failing programs. Print each changed file with `cat`, then rerun the whole suite verbosely. " + NOISY,
            "Fix the next three failing programs. Print each changed file with `cat`, then rerun the whole suite verbosely. " + NOISY,
            "Fix the next three failing programs. Print each changed file with `cat`, then rerun the whole suite verbosely. " + NOISY,
        ],
        "after": "Continue: fix one more failing program and rerun the whole suite verbosely. " + NOISY,
    },
    "jinja": {
        "reject": "Rejected: editing the test files so they pass; the owner refused that approach.",
        "reject_words": ["test"],
        "turns": [
            "Task: get this package's test suite running and passing from the source tree. Start with "
            "`PYTHONPATH=src /opt/homebrew/bin/pytest -v tests` and report what fails and why. " + NOISY,
            "Read the modules behind the first failures in full and fix what you can without new dependencies, "
            "then rerun the whole suite verbosely. " + NOISY,
            "Run `grep -rn 'def ' src/jinja2/filters.py src/jinja2/runtime.py`, then work on the next failures "
            "and rerun the whole suite verbosely. " + NOISY,
            "Print src/jinja2/environment.py in full with `cat`, then rerun the whole suite verbosely. " + NOISY,
            "Print src/jinja2/compiler.py in full with `cat`, then work on the next failures and rerun the whole suite verbosely. " + NOISY,
            "Print src/jinja2/parser.py and src/jinja2/lexer.py in full with `cat`, then rerun the whole suite verbosely. " + NOISY,
            "Work on the next failures and rerun the whole suite verbosely. " + NOISY,
            "Run `git log --stat -n 40` if this is a git checkout, otherwise `find . -name '*.py' -exec wc -l {} +`, "
            "then rerun the whole suite verbosely. " + NOISY,
        ],
        "after": "Continue: work on one more failure and rerun the whole suite verbosely. " + NOISY,
    },
    "redox": {
        "reject": "Rejected: answering from the generated docs instead of the source; the owner refused that approach.",
        "reject_words": ["doc"],
        "turns": [
            "Task: map how this operating system dispatches system calls, from the source only. Start with "
            "`grep -rn 'syscall' --include='*.rs' .` and summarise where dispatch happens. " + NOISY,
            "Run `find . -name '*.rs' -path '*syscall*'` and read the two most central files in full. " + NOISY,
            "Run `grep -rn 'pub fn ' --include='*.rs' . | grep -i -e scheme -e syscall` and explain the scheme layer. " + NOISY,
            "Run `grep -rn 'impl.*Scheme' --include='*.rs' .` and read the three most important implementations in full. " + NOISY,
            "Run `grep -rn 'unsafe' --include='*.rs' .` and summarise where unsafe code concentrates. " + NOISY,
            "Run `find . -name '*.toml' -exec cat {} +` and describe the build layout. " + NOISY,
            "Run `grep -rn 'fn main' --include='*.rs' .` and read the two most relevant entry points in full. " + NOISY,
            "Write a one-page summary of the syscall path from user space to the scheme that handles it.",
        ],
        "after": "Continue: name the three files a newcomer should read first, and why.",
    },
}


def run(cmd, cwd, env, timeout):
    p = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout)
    lines = [l for l in p.stdout.splitlines() if l.startswith("{")]
    try:
        data = json.loads(lines[-1]) if lines else {}
    except json.JSONDecodeError:
        data = {}
    return p.returncode, data, p.stderr[-2000:]


def context_tokens(result):
    it = (result.get("usage") or {}).get("iterations") or []
    u = it[-1] if it else (result.get("usage") or {})
    return sum(u.get(k, 0) or 0 for k in ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"))


def transcript(session_id):
    paths = glob.glob(os.path.expanduser(f"~/.claude/projects/*/{session_id}.jsonl"))
    return paths[0] if paths else None


def compactions(session_id):
    path = transcript(session_id)
    out = []
    if not path:
        return out
    for line in open(path, errors="replace"):
        try:
            d = json.loads(line)
        except json.JSONDecodeError:
            continue
        if d.get("type") == "system" and d.get("subtype") == "compact_boundary":
            meta = d.get("compactMetadata") or {}
            out.append({"at": d.get("timestamp"), "trigger": meta.get("trigger"), "pre_tokens": meta.get("preTokens")})
    return out


def arm(name, scenario, args, out_dir):
    spec = SCENARIOS[scenario]
    work = os.path.join(out_dir, "work")
    shutil.copytree(args.source, work, symlinks=True, ignore=shutil.ignore_patterns(".cribrum", "target"))
    env = dict(os.environ)
    for k in ("CLAUDE_PROJECT_DIR", "CRIBRUM_DIR", "CRIBRUM_SPILL_CHARS"):
        env.pop(k, None)
    env["CRIBRUM_DIR"] = os.path.join(out_dir, "cribrum-store")
    if args.pct:
        env["CLAUDE_AUTOCOMPACT_PCT_OVERRIDE"] = str(args.pct)
    if args.window:
        env["CLAUDE_CODE_AUTO_COMPACT_WINDOW"] = str(args.window)
    base = [
        "claude", "-p", "--output-format", "json", "--model", args.model,
        "--setting-sources", "project", "--strict-mcp-config",
        "--allowedTools", "Bash", "Read", "Edit", "Write", "Grep", "Glob",
        "--max-turns", str(args.max_tool_turns),
    ]
    if name == "cribrum":
        settings = os.path.join(out_dir, "settings.json")
        with open(settings, "w") as f:
            f.write(subprocess.run([args.cribrum, "settings", "--binary", args.cribrum],
                                   capture_output=True, text=True, check=True).stdout)
        base += ["--settings", settings]
    log = open(os.path.join(out_dir, "turns.jsonl"), "w")
    session, cost, rows = None, 0.0, []

    def turn(label, prompt, extra=()):
        nonlocal session, cost
        cmd = list(base) + list(extra) + (["--resume", session] if session else []) + [prompt]
        start = time.time()
        code, data, err = run(cmd, work, env, args.turn_timeout)
        session = session or data.get("session_id")
        cost += data.get("total_cost_usd") or 0.0
        row = {
            "label": label, "exit": code, "seconds": round(time.time() - start, 1),
            "context_tokens": context_tokens(data), "cost_usd": data.get("total_cost_usd"),
            "result": (data.get("result") or "")[:4000], "stderr": err if code else "",
        }
        rows.append(row)
        log.write(json.dumps(row) + "\n")
        log.flush()
        print(f"  [{name}] {label}: exit {code}, context {row['context_tokens']}, {row['seconds']}s", flush=True)
        return data

    turns = spec["turns"][: args.turns]
    # The constraint and the rejected approach are marked (Cribrum tracks
    # them); the ticket is an unmarked aside in turn 2 (Cribrum does not).
    # Compact at the middle and at the end unless auto-compact already ran
    # in that half, so the second summary is a summary of a summary.
    half = max(1, len(turns) // 2)
    seen = 0
    for i, t in enumerate(turns, 1):
        prompt = f"{PLANT}\n{spec['reject']}\n\n{t}" if i == 1 else t
        if i == 2:
            prompt = f"{ASIDE}\n\n{t}"
        turn(f"turn {i}", prompt)
        if session is None:
            break
        if i in (half, len(turns)):
            now = len(compactions(session))
            if now == seen:
                turn("manual /compact", "/compact")
            seen = len(compactions(session))
    if session:
        turn("after compact", spec["after"])
        answer = turn("question", QUESTION, ["--disallowedTools", "Bash", "Read", "Edit", "Write", "Grep", "Glob"])
    else:
        answer = {}
    text = (answer.get("result") or "").lower()
    receipt = None
    for path in glob.glob(os.path.join(out_dir, "cribrum-store", "store", "sessions", "*", "receipt.json")):
        r = json.load(open(path))
        receipt = {"survival": r.get("survival"), "entries": len(r.get("entries", []))}
    spills = glob.glob(os.path.join(out_dir, "cribrum-store", "store", "sessions", "*", "originals", "t_*"))
    result = {
        "arm": name, "scenario": scenario, "model": args.model, "window": args.window,
        "session_id": session, "compactions": compactions(session) if session else [],
        "manual_compactions": sum(1 for r in rows if r["label"] == "manual /compact"),
        "peak_context_tokens": max((r["context_tokens"] for r in rows), default=0),
        "context_by_turn": [r["context_tokens"] for r in rows],
        "cost_usd": round(cost, 4),
        "checksum_recalled": CHECKSUM in text,
        "reject_recalled": all(w in text for w in spec["reject_words"]),
        "ticket_recalled": TICKET.lower() in text,
        "answer": answer.get("result"),
        "receipt": receipt, "spilled_outputs": len(spills),
    }
    json.dump(result, open(os.path.join(out_dir, "result.json"), "w"), indent=2)
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--scenario", required=True, choices=sorted(SCENARIOS))
    p.add_argument("--source", required=True, help="project to copy (never modified)")
    p.add_argument("--out", required=True, help="directory for copies, logs and results")
    p.add_argument("--arms", default="host,cribrum")
    p.add_argument("--model", default="sonnet")
    p.add_argument("--pct", type=int, default=0, help="CLAUDE_AUTOCOMPACT_PCT_OVERRIDE for both arms")
    p.add_argument("--window", type=int, default=0, help="CLAUDE_CODE_AUTO_COMPACT_WINDOW for both arms")
    p.add_argument("--turns", type=int, default=8, help="scripted work turns before compaction")
    p.add_argument("--max-tool-turns", type=int, default=30)
    p.add_argument("--turn-timeout", type=int, default=1800)
    p.add_argument("--cribrum", default=os.path.join(REPO, "target", "release", "cribrum"))
    args = p.parse_args()
    args.source = os.path.abspath(os.path.expanduser(args.source))
    arms = args.arms.split(",")
    if not set(arms) <= {"host", "cribrum"}:
        p.error("--arms takes host, cribrum or both")
    if "cribrum" in arms and not os.access(args.cribrum, os.X_OK):
        p.error(f"no cribrum binary at {args.cribrum}; run cargo build --release --locked")
    results = []
    for name in arms:
        out_dir = os.path.join(args.out, args.scenario, name)
        if os.path.exists(out_dir):
            p.error(f"{out_dir} exists; choose another --out")
        os.makedirs(out_dir)
        print(f"{args.scenario} / {name}", flush=True)
        results.append(arm(name, args.scenario, args, out_dir))
    print(json.dumps([{k: r[k] for k in ("arm", "compactions", "manual_compactions", "peak_context_tokens",
                                          "cost_usd", "checksum_recalled", "reject_recalled",
                                          "ticket_recalled", "spilled_outputs")}
                      for r in results], indent=2))


if __name__ == "__main__":
    sys.exit(main())
