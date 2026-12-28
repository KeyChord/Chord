export type Command = { command: string; output: string; failed: boolean; background: boolean };
/** A call of a stand-in (`world.ts`). */
export type Call = { tool: string; args: string[]; cwd: string };
export type Transcript = {
  commands: Command[];
  calls: Call[];
  /** The closing message of every turn. */
  answer: string;
  dollars: number;
  turns: number;
  problem?: string;
};

/** Reads what `claude -p --output-format stream-json` wrote. */
export function readTranscript(stdout: string, calls: string): Transcript {
  const transcript: Transcript = {
    commands: [],
    calls: calls
      .split("\n")
      .filter(Boolean)
      .map((line) => {
        const [tool = "", cwd = "", ...args] = line.split("\t").slice(0, -1);
        return { tool, cwd, args };
      }),
    answer: "",
    dollars: 0,
    turns: 0,
    problem: "no result",
  };
  const open = new Map<string, Command>();
  for (const text of stdout.split("\n")) {
    if (!text.startsWith("{")) continue;
    let line: any;
    try {
      line = JSON.parse(text);
    } catch {
      continue; // Cut off when the trial ran out of time.
    }
    if (line.type === "result") {
      transcript.answer += `${line.result ?? ""}\n`;
      transcript.dollars = Math.max(transcript.dollars, line.total_cost_usd ?? 0);
      transcript.turns += line.num_turns ?? 0;
      transcript.problem = line.is_error ? String(line.result ?? line.subtype) : undefined;
    }
    if (!Array.isArray(line.message?.content)) continue;
    for (const block of line.message.content) {
      if (block.type === "tool_use" && ["Bash", "Monitor"].includes(block.name)) {
        const command: Command = {
          command: block.input?.command ?? "",
          output: "",
          failed: false,
          background: block.name === "Monitor" || block.input?.run_in_background === true,
        };
        transcript.commands.push(command);
        open.set(block.id, command);
      }
      const command = block.type === "tool_result" && open.get(block.tool_use_id);
      if (!command) continue;
      command.failed = block.is_error === true;
      command.output =
        typeof block.content === "string"
          ? block.content
          : (block.content ?? []).map((part: { text?: string }) => part.text ?? "").join("\n");
    }
  }
  return transcript;
}

/** A command without here-documents and quoted text, which only look like commands. */
export const withoutText = (command: string) =>
  command
    .replaceAll(/<<-?\s*(['"]?)(\w+)\1[\s\S]*?\n\s*\2\b/g, " ")
    .replaceAll(/'[^']*'/g, "''")
    .replaceAll(/"(?:[^"\\]|\\.)*"/g, '""');
