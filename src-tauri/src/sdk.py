"""Private stdio adapter for explicitly trusted, user-reviewed Python jobs."""
import sys, json, time, types, traceback

inp, out = sys.stdin, sys.stdout
sys.stdin = None

def send(kind, **body):
    print(json.dumps(dict(kind=kind, **body), ensure_ascii=True), file=out, flush=True)

class Console:
    def write(self, data):
        if data:
            send("print", text=data)
        return len(data)
    def flush(self):
        pass

sys.stdout = sys.stderr = Console()
def call(kind, **args):
    send(kind, **args)
    line = inp.readline()
    if not line:
        raise SystemExit(1)
    reply = json.loads(line)
    if "error" in reply:
        raise RuntimeError(reply["error"])
    return reply["value"]

class Device:
    def __init__(self, name):
        self.name = name
    def execute(self, command, timeout_ms=30000):
        data = call("execute", name=self.name, command=command, timeout=timeout_ms)
        return types.SimpleNamespace(command_id=data["commandId"], **data)
    def history(self, **options):
        return call("history", name=self.name, options=options)

class Task:
    def __init__(self, config):
        self.params = config.get("params", {})
        self.sessions = config["sessions"]
        self.aliases = config.get("aliases", {})
    def target(self, name):
        name = self.aliases.get(name, name)
        if self.sessions.count(name) != 1:
            raise ValueError("Unknown or ambiguous target: " + str(name))
        return Device(name)
    def check_cancelled(self):
        call("check")
    def wait(self, seconds):
        time.sleep(seconds)
        self.check_cancelled()
    def record(self, **data):
        send("record", data=data)
    def report_issue(self, sample, command_id):
        self.record(issue=sample, command_id=command_id)

config = json.loads(inp.readline())
sdk = sys.modules["shellmind"] = types.ModuleType("shellmind")
sdk.task = Task(config)
try:
    exec(compile(config["script"], "<ShellMind>", "exec"), {"__name__": "__main__"})
    send("done")
except BaseException:
    send("error", text=traceback.format_exc())
