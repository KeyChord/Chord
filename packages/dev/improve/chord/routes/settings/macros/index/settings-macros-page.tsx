import type { ChordMacroEntry, ChordMacroName } from "@chord/dev.improve.chord.lib.typeshare";
import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import {
  FlexRender,
  tableFeatures,
  useTable,
  type ColumnDef,
} from "@chord/com.npmjs.tanstack__react-table";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { GroupCard } from "@chord/dev.improve.chord.components.ui.group-card";
import { KeyLabel } from "@chord/dev.improve.chord.components.ui.kbd";
import {
  desktopPlatform,
  StateQueries,
  useChordMacrosState,
} from "@chord/dev.improve.chord.lib.state";
import {
  SegmentedControl,
  segmentPanelProps,
} from "@chord/dev.improve.chord.routes.settings._components.segmented-control";
import { toast } from "@chord/dev.improve.chord.components.ui.toast";
import { useDrafts } from "@chord/dev.improve.chord.lib.state/drafts";
import { errorMessage } from "@chord/dev.improve.chord.lib.state/query-client";
import { Braces, Hash, Pencil, Trash2 } from "lucide-react";
import { Fragment, useId, useMemo, useState, type ComponentProps } from "react";
import { sequenceLines, sequenceToText, textToSequence } from "#macro-sequence-text";
import { isSaveShortcut } from "#save-shortcut";

export function SettingsMacrosPage() {
  return (
    <StateQueries queries={[useChordMacrosState()]}>
      {(state) => <MacrosContent entries={state.entries} />}
    </StateQueries>
  );
}

type View = "macros" | "buffers";

/**
 * Two tabs: Macros, a table of named macros with a form to add one at the end, and Buffers,
 * the nine temporary buffers as rows you edit in place.
 */
export function MacrosContent({ entries }: { entries: ChordMacroEntry[] }) {
  const idPrefix = useId();
  const [view, setView] = useState<View>("macros");
  const named = entries.filter((entry) => entry.target.type === "named");
  const panel = (value: View) => segmentPanelProps(idPrefix, value, view);
  return (
    <div className="mac-page">
      <div className="mac-toolbar">
        <SegmentedControl
          label="Macros views"
          segments={[
            { value: "macros", label: "Macros" },
            { value: "buffers", label: "Buffers" },
          ]}
          value={view}
          onChange={setView}
          idPrefix={idPrefix}
        />
      </div>
      <div {...panel("macros")}>
        <div className="mac-section">
          <GroupCard
            icon={<Braces size={17} strokeWidth={1.6} />}
            title="Named macros"
            subtitle={
              <>
                Type <code>{"\\name="}</code> while typing a chord to insert one. Names starting
                with a digit clear when Chord restarts.
              </>
            }
            count={named.length}
            listLabel="Named macros"
          >
            <NamedMacroTable entries={named} />
          </GroupCard>
        </div>
      </div>
      <div {...panel("buffers")}>
        <div className="mac-section">
          <GroupCard
            icon={<Hash size={17} strokeWidth={1.6} />}
            title="Temporary buffers"
            subtitle={
              <>
                Type <code>{"\\1"}</code> to <code>{"\\9"}</code> to insert one. They clear when
                Chord restarts.
              </>
            }
            listLabel="Temporary buffers"
          >
            {Array.from({ length: 9 }, (_, index) => {
              const digit = index + 1;
              const entry = entries.find(
                (candidate) =>
                  candidate.target.type === "buffer" && candidate.target.value === digit,
              );
              return (
                <BufferRow key={`${digit}:${entry?.sequence ?? ""}`} digit={digit} entry={entry} />
              );
            })}
            <p className="mac-row mac-row-muted mac-card-note">
              <EnterHint />
            </p>
          </GroupCard>
        </div>
      </div>
    </div>
  );
}

/** A macro's form as typed so far, under its reference, or `NEW_MACRO` for the one being added. */
interface MacroDraft {
  name: string;
  text: string;
}

const NEW_MACRO = "new";

function isMacroDraft(value: unknown): value is MacroDraft {
  return (
    !!value &&
    typeof value === "object" &&
    "name" in value &&
    typeof value.name === "string" &&
    "text" in value &&
    typeof value.text === "string"
  );
}

function useMacroDrafts() {
  return useDrafts("macros", isMacroDraft);
}

function savedMacro(entry?: ChordMacroEntry): MacroDraft {
  return {
    name: entry?.target.type === "named" ? entry.target.value : "",
    text: sequenceToText(entry?.sequence ?? ""),
  };
}

const features = tableFeatures({});

/** One row per named macro, in Chord's order (by name); a row being edited becomes its form. */
function NamedMacroTable({ entries }: { entries: ChordMacroEntry[] }) {
  const [drafts, updateDraft] = useMacroDrafts();
  const columns = useMemo<ColumnDef<typeof features, ChordMacroEntry>[]>(
    () => [
      {
        id: "name",
        header: "Name",
        cell: ({ row }) => (
          <code className="mac-row-title font-mono">{reference(row.original.target)}</code>
        ),
      },
      {
        id: "sequence",
        header: "Sequence",
        cell: ({ row }) => <SequencePreview sequence={row.original.sequence} />,
      },
      {
        id: "lifetime",
        header: "Lifetime",
        cell: ({ row }) => (
          <span className="mac-row-detail">
            {row.original.persistent ? "Kept" : "Until restart"}
          </span>
        ),
      },
      {
        id: "actions",
        header: () => <span className="sr-only">Actions</span>,
        cell: ({ row }) => (
          <MacroActions
            entry={row.original}
            onEdit={() => updateDraft(row.id, () => savedMacro(row.original))}
          />
        ),
      },
    ],
    [updateDraft],
  );
  const table = useTable({
    features,
    columns,
    data: entries,
    getRowId: (entry) => reference(entry.target),
  });
  const columnCount = columns.length;
  return (
    <table className="mac-table" aria-label="Named macros">
      {entries.length > 0 && (
        <thead>
          {table.getHeaderGroups().map((group) => (
            <tr key={group.id}>
              {group.headers.map((header) => (
                <th key={header.id} scope="col" data-column={header.column.id}>
                  <FlexRender header={header} />
                </th>
              ))}
            </tr>
          ))}
        </thead>
      )}
      <tbody>
        {table.getRowModel().rows.map((row) =>
          drafts[row.id] ? (
            <tr key={row.id}>
              <td colSpan={columnCount}>
                <NamedMacroEditor
                  entry={row.original}
                  onDone={() => updateDraft(row.id, () => null)}
                />
              </td>
            </tr>
          ) : (
            <tr key={row.id}>
              {row.getAllCells().map((cell) => (
                <td key={cell.id} data-column={cell.column.id}>
                  <FlexRender cell={cell} />
                </td>
              ))}
            </tr>
          ),
        )}
      </tbody>
      <tfoot>
        <tr>
          <td colSpan={columnCount}>
            <NamedMacroEditor />
          </td>
        </tr>
      </tfoot>
    </table>
  );
}

function NamedMacroEditor({ entry, onDone }: { entry?: ChordMacroEntry; onDone?: () => void }) {
  const key = entry ? reference(entry.target) : NEW_MACRO;
  const [drafts, updateDraft] = useMacroDrafts();
  const { name, text } = drafts[key] ?? savedMacro(entry);
  const edit = (change: Partial<MacroDraft>) => updateDraft(key, () => ({ name, text, ...change }));
  const save = useMutation({
    mutationFn: () =>
      taurpc.setChordMacro(
        { type: "named", value: name },
        textToSequence(text),
        entry?.target ?? null,
      ),
    meta: { inlineError: true },
    onSuccess: () => {
      updateDraft(key, () => null);
      onDone?.();
    },
  });
  return (
    <form
      className="mac-macro-form"
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <div className="mac-macro-fields">
        <input
          className="mac-field"
          value={name}
          onChange={(event) => edit({ name: event.target.value })}
          required
          placeholder={entry ? "Name" : "New macro name"}
          spellCheck={false}
          autoCapitalize="none"
          autoCorrect="off"
          aria-label={entry ? `Name for ${reference(entry.target)}` : "New macro name"}
          disabled={save.isPending}
        />
        <SequenceTextarea
          value={text}
          onValueChange={(next) => edit({ text: next })}
          placeholder="Text to insert"
          aria-label={entry ? `Sequence for ${reference(entry.target)}` : "New macro sequence"}
          disabled={save.isPending}
        />
        <div className="mac-macro-actions">
          {onDone && (
            <button type="button" className="mac-button" onClick={onDone} disabled={save.isPending}>
              Cancel
            </button>
          )}
          <button
            type="submit"
            className="mac-button"
            data-default
            disabled={!name || save.isPending}
          >
            {save.isPending ? "Saving…" : entry ? "Save" : "Add"}
          </button>
        </div>
      </div>
      {name && (
        <p className="mac-row-subtitle">
          <code>{reference({ type: "named", value: name })}</code> ·{" "}
          {/^[0-9]/.test(name) ? "Clears when Chord restarts" : "Kept across restarts"}
        </p>
      )}
      {save.isError && <MacroError error={save.error} />}
    </form>
  );
}

/** Edit and Delete; a failed delete shows as a toast, like other failed actions. */
function MacroActions({ entry, onEdit }: { entry: ChordMacroEntry; onEdit: () => void }) {
  const restore = useMutation({
    mutationFn: () => taurpc.setChordMacro(entry.target, entry.sequence, null),
  });
  const remove = useMutation({
    mutationFn: () => taurpc.removeChordMacro(entry.target),
    onSuccess: () =>
      toast(`Deleted ${reference(entry.target)}`, {
        actionProps: { children: "Undo", onPress: () => restore.mutate() },
      }),
  });
  return (
    <span className="flex justify-end">
      <button
        type="button"
        className="mac-button"
        data-icon
        data-borderless
        aria-label={`Edit ${reference(entry.target)}`}
        title="Edit"
        onClick={onEdit}
        disabled={remove.isPending}
      >
        <Pencil size={14} aria-hidden="true" />
      </button>
      <button
        type="button"
        className="mac-button"
        data-icon
        data-borderless
        aria-label={`Delete ${reference(entry.target)}`}
        title="Delete"
        onClick={() => remove.mutate()}
        disabled={remove.isPending}
      >
        <Trash2 size={14} aria-hidden="true" />
      </button>
    </span>
  );
}

function BufferRow({ digit, entry }: { digit: number; entry?: ChordMacroEntry }) {
  const target: ChordMacroName = { type: "buffer", value: digit };
  const key = reference(target);
  const [drafts, updateDraft] = useMacroDrafts();
  const text = drafts[key]?.text ?? sequenceToText(entry?.sequence ?? "");
  const sequence = textToSequence(text);
  const setText = (next: string) =>
    updateDraft(key, () =>
      textToSequence(next) === (entry?.sequence ?? "") ? null : { name: "", text: next },
    );
  const save = useMutation({
    mutationFn: () => taurpc.setChordMacro(target, sequence, null),
    meta: { inlineError: true },
    onSuccess: () => updateDraft(key, () => null),
  });
  const clear = useMutation({
    mutationFn: () => taurpc.removeChordMacro(target),
    meta: { inlineError: true },
    onSuccess: () => updateDraft(key, () => null),
  });
  const pending = save.isPending || clear.isPending;
  const dirty = sequence !== (entry?.sequence ?? "");
  return (
    <form
      role="listitem"
      className="mac-row mac-buffer-row"
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      {/* Multiline buffers grow downward; the label and buttons stay on the first line. */}
      <label htmlFor={`macro-buffer-${digit}`} className="mac-buffer-label">{`\\${digit}`}</label>
      <div className="min-w-0 flex-1">
        <SequenceTextarea
          id={`macro-buffer-${digit}`}
          aria-label={`Buffer ${digit} sequence`}
          value={text}
          onValueChange={setText}
          placeholder="Empty"
          disabled={pending}
        />
        {(save.isError || clear.isError) && <MacroError error={save.error ?? clear.error} />}
      </div>
      {dirty && (
        <button type="submit" className="mac-button" data-default disabled={pending}>
          {save.isPending ? "Saving…" : "Save"}
        </button>
      )}
      <button
        type="button"
        className="mac-button"
        data-borderless
        aria-label={`Clear buffer ${digit}`}
        disabled={pending || !entry}
        onClick={() => clear.mutate()}
      >
        Clear
      </button>
    </form>
  );
}

function EnterHint() {
  return (
    <>
      Each new line is an Enter key press;{" "}
      <kbd>
        {desktopPlatform === "macos" ? (
          <>
            <KeyLabel label="⌘" />
            <KeyLabel label="↩" />
          </>
        ) : (
          "Ctrl+Enter"
        )}
      </kbd>{" "}
      saves.
    </>
  );
}

/**
 * Enter inserts a line break, which is saved as an Enter key press; the save
 * shortcut submits the form, since Enter no longer does.
 */
function SequenceTextarea({
  value,
  onValueChange,
  className,
  ...props
}: Omit<ComponentProps<"textarea">, "value" | "onChange" | "rows"> & {
  value: string;
  onValueChange: (value: string) => void;
}) {
  return (
    <textarea
      {...props}
      value={value}
      onChange={(event) => onValueChange(event.target.value)}
      onKeyDown={(event) => {
        if (isSaveShortcut(event)) {
          event.preventDefault();
          event.currentTarget.form?.requestSubmit();
        }
      }}
      // Sizes to the content where `field-sizing` is unsupported.
      rows={value.split("\n").length}
      spellCheck={false}
      autoCapitalize="none"
      autoCorrect="off"
      className={`mac-field mac-textarea ${className ?? ""}`}
    />
  );
}

/** Shows each Enter key press as ↩ at the end of its line, including a trailing one. */
function SequencePreview({ sequence }: { sequence: string }) {
  const lines = sequenceLines(sequence);
  return (
    <p className="mac-sequence">
      {sequence === ""
        ? "(empty sequence)"
        : lines.map((line, index) => (
            <Fragment key={index}>
              {line}
              {index < lines.length - 1 && (
                <>
                  <span title="Enter" className="opacity-60">
                    ↩
                  </span>
                  {"\n"}
                </>
              )}
            </Fragment>
          ))}
    </p>
  );
}

/**
 * As in the chord overlay's suggestions: `\name=`, except names that `\1`–`\9` or, in
 * text, the special keys `\n`, `\up`, `\left`, `\down`, and `\right` would claim.
 */
function reference(target: ChordMacroName) {
  if (target.type === "buffer") return `\\${target.value}`;
  return /^(?:[1-9]|n|up|left|down|right)/.test(target.value)
    ? `\\=${target.value}=`
    : `\\${target.value}=`;
}

function MacroError({ error }: { error: unknown }) {
  return (
    <p role="alert" className="mac-row-subtitle wrap-anywhere whitespace-pre-wrap text-destructive">
      {errorMessage(error, "Could not update this macro. Try again.")}
    </p>
  );
}
