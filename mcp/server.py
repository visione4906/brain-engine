"""The brain as an MCP server - a shim, on purpose.

Any MCP-capable chat client plugs this in and gets the brain as tools;
the model in the chat becomes a replaceable front-end. The shim OWNS NO
LOGIC: every tool shells the engine binary and returns its text VERBATIM,
because the engine's output is the contract - a match arrives welded to
its discard log and a number to its caveat, and passing text through
whole is what keeps them welded. The one non-engine tool reads
situation_types.py, the same file the engine checks parity against, so
the model translates plain English into the CLOSED vocabulary instead of
inventing values.

Root: BRAIN_ROOT env var, else the parent of this file's directory (the
shim lives at <root>/mcp/server.py). Point BRAIN_ROOT at the instance
that carries the body; the agnostic organ bank works the same way.
"""
import os
import subprocess
import sys

from mcp.server.mcpserver import MCPServer

ROOT = os.environ.get("BRAIN_ROOT") or os.path.dirname(
    os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

server = MCPServer(
    name="brain",
    instructions=(
        "The brain proposes one action from comparable operators' cases and "
        "warns from the failures; it never decides, and neither do you. "
        "WORKFLOW: call situation_vocab first and translate the operator's "
        "words into the closed vocabulary - omit any axis the operator did "
        "not state, because omitted means not_stated and scores nothing. "
        "Then match or propose, and RELAY THE OUTPUT FAITHFULLY: the "
        "discard log and every caveat are part of the answer, not "
        "decoration. Do not re-rank, do not summarise away a warning, do "
        "not quote a number without the text the engine printed under it."
    ),
)


def _engine():
    release = os.path.join(ROOT, "engine", "target", "release", "brain.exe")
    debug = os.path.join(ROOT, "engine", "target", "debug", "brain.exe")
    return release if os.path.exists(release) else debug


def _run(args):
    binary = _engine()
    if not os.path.exists(binary):
        return (f"engine binary not found at {binary}. build it: "
                f"cd {ROOT}/engine && cargo build --release")
    p = subprocess.run([binary] + args, cwd=ROOT, capture_output=True,
                       text=True, encoding="utf-8", errors="replace",
                       timeout=300)
    out = f"$ brain {' '.join(args)}\n{p.stdout}"
    if p.stderr.strip():
        out += f"\n[stderr]\n{p.stderr}"
    if p.returncode != 0:
        out += f"\n[exit {p.returncode}]"
    return out


def _axes(stage, constraint, cash, channel, headcount, tried):
    pairs = [("stage", stage), ("constraint", constraint), ("cash", cash),
             ("channel", channel), ("headcount", headcount), ("tried", tried)]
    return [f"{k}={v}" for k, v in pairs if v]


@server.tool(description=(
    "The closed vocabularies a situation is described in, with definitions, "
    "plus the action types and their stated opposition pairs. Call this "
    "FIRST and pick values from it - an axis the operator did not state is "
    "omitted, never guessed."))
def situation_vocab() -> dict:
    import situation_types as st
    return {
        "stage": st.STAGES,
        "binding_constraint": st.CONSTRAINTS,
        "cash_position": st.CASH_POSITIONS,
        "channel": st.CHANNELS,
        "headcount": st.HEADCOUNTS,
        "already_tried": st.TRIED,
        "action_type": st.ACTION_TYPES,
        "opposes": st.OPPOSES,
    }


@server.tool(description=(
    "Comparable finished cases for a situation: survivors ranked, AND the "
    "discard log saying what was excluded and why. Axes omitted = "
    "not_stated. tried takes one already_tried value."))
def brain_match(stage: str = "", constraint: str = "", cash: str = "",
                channel: str = "", headcount: str = "", tried: str = "") -> str:
    return _run(["match"] + _axes(stage, constraint, cash, channel, headcount, tried))


@server.tool(description=(
    "ONE proposed action from the best-scoring case that did not fail, "
    "with counter-cases (failed nearby, or took the stated opposite), stop "
    "warnings, and the discard log. Relay it whole."))
def brain_propose(stage: str = "", constraint: str = "", cash: str = "",
                  channel: str = "", headcount: str = "", tried: str = "") -> str:
    return _run(["propose"] + _axes(stage, constraint, cash, channel, headcount, tried))


@server.tool(description=(
    "Open a decision: a case with a situation and a question and no "
    "outcome yet. ASCII question only."))
def brain_open(question: str, stage: str = "", constraint: str = "",
               cash: str = "", channel: str = "", headcount: str = "",
               tried: str = "") -> str:
    return _run(["open"] + _axes(stage, constraint, cash, channel, headcount, tried)
                + ["--question", question])


@server.tool(description=(
    "Record what should follow and by when. The case file must then be "
    "COMMITTED to git before the outcome - close refuses otherwise."))
def brain_expect(case_id: str, by: str, expectation: str) -> str:
    return _run(["expect", case_id, "--by", by, expectation])


@server.tool(description=(
    "Close a case with what happened. verdict is hit|miss|partial and "
    "judges the EXPECTATION; action is the TYPE of move actually taken, "
    "stated by the operator - one of the action_type vocabulary."))
def brain_close(case_id: str, outcome: str, verdict: str, action: str) -> str:
    return _run(["close", case_id, "--outcome", outcome, "--verdict", verdict,
                 "--action", action])


@server.tool(description=(
    "Ranked candidate source spans for a claim id. LEADS, never citations: "
    "nothing may enter a source field until a person reads the span."))
def brain_trace(claim_id: str) -> str:
    return _run(["sources", "trace", claim_id])


@server.tool(description=(
    "Run every check the engine has - parities, counts, index verify, the "
    "holdout - and return the full text. Exit status is in the output."))
def brain_check() -> str:
    return _run(["check"])


if __name__ == "__main__":
    server.run("stdio")
