import { useEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, FormEvent, PointerEvent as Press } from "react";

import { Loader } from "@/components/dithercn/loader";
import { cn } from "@/lib/utils";

import { loadPicture } from "../app-picture";
import type { AppPicture } from "../app-picture";
import { MAX_APPS } from "./api";
import type { AppItem } from "./api";
import { Button, Icon, Tile } from "./parts";
import type { Change, FoundApps } from "./use-setup";

const pictures = new Map<string, AppPicture | null>();

/** The same pictures the keys use. The server only knows them by position, so they load while the list is settled. */
const usePictures = (apps: AppItem[], settled: boolean) => {
  const [, redraw] = useState(0);
  const now = useRef(apps);
  now.current = apps;
  useEffect(() => {
    if (!settled) return;
    apps.forEach(({ target }, i) => {
      if (pictures.has(target)) return;
      pictures.set(target, null);
      loadPicture(i).then(
        (picture) => {
          // The list moved while it loaded, so this may be another app's picture.
          if (now.current[i]?.target !== target) return void pictures.delete(target);
          pictures.set(target, picture);
          redraw((n) => n + 1);
        },
        () => undefined,
      );
    });
  }, [apps, settled]);
};

const Thumb = ({ app }: { app: AppItem }) => {
  const picture = pictures.get(app.target);
  return (
    <span className="thumb" aria-hidden="true" style={picture?.tint ? ({ "--tint": picture.tint } as CSSProperties) : undefined}>
      {picture ? (
        <img src={picture.url} alt="" draggable={false} className={cn(picture.tint && "ico", picture.tiny && "tiny")} />
      ) : (
        app.name.trim().charAt(0).toUpperCase()
      )}
    </span>
  );
};

const move = <T,>(list: readonly T[], from: number, to: number) => {
  const next = [...list];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
};

type ListProps = {
  apps: AppItem[];
  settled: boolean;
  onMove: (from: number, to: number) => void;
  onRemove: (index: number) => void;
};

const Chosen = ({ apps, settled, onMove, onRemove }: ListProps) => {
  usePictures(apps, settled);
  const list = useRef<HTMLOListElement>(null);
  /** The row being dragged: where it started and where it is now. */
  const [drag, setDrag] = useState<{ from: number; to: number } | null>(null);
  const start = useRef({ y: 0, row: 1 });
  /** What gets the keyboard back after the list has changed. */
  const next = useRef<{ index: number; what: string } | null>(null);

  useEffect(() => {
    if (!next.current) return;
    const { index, what } = next.current;
    next.current = null;
    const rows = list.current?.children;
    const row = rows?.[Math.min(index, rows.length - 1)];
    (row?.querySelector<HTMLElement>(`[data-what=${what}]`) ?? document.querySelector<HTMLElement>("#apps h2"))?.focus();
  }, [apps]);

  const shown = drag ? move(apps, drag.from, drag.to) : apps;
  const step = (index: number, by: number, what: string) => {
    const to = index + by;
    if (to < 0 || to >= apps.length) return;
    next.current = { index: to, what };
    onMove(index, to);
  };
  const grab = (event: Press, index: number) => {
    if (event.button !== 0 || !list.current) return;
    event.preventDefault();
    const rows = list.current.children;
    const pitch = rows.length > 1 ? rows[1].getBoundingClientRect().top - rows[0].getBoundingClientRect().top : 1;
    start.current = { y: event.clientY + scrollY, row: pitch };
    setDrag({ from: index, to: index });
  };
  // On the window, so letting go anywhere ends it. The row itself moves in the page, which would lose a captured pointer.
  useEffect(() => {
    if (!drag) return;
    const place = (event: PointerEvent) => {
      const by = Math.round((event.clientY + scrollY - start.current.y) / start.current.row);
      return Math.max(0, Math.min(apps.length - 1, drag.from + by));
    };
    const pull = (event: PointerEvent) => {
      const to = place(event);
      if (to !== drag.to) setDrag({ ...drag, to });
    };
    const cancel = () => setDrag(null);
    // Worked out again here: after a quick flick, what is on screen can be a step behind.
    const drop = (event: PointerEvent) => {
      const to = place(event);
      if (to !== drag.from) onMove(drag.from, to);
      cancel();
    };
    const escape = (event: KeyboardEvent) => event.key === "Escape" && cancel();
    const off = new AbortController();
    const { signal } = off;
    addEventListener("pointermove", pull, { signal });
    addEventListener("pointerup", drop, { signal });
    addEventListener("pointercancel", cancel, { signal });
    addEventListener("blur", cancel, { signal });
    addEventListener("keydown", escape, { signal });
    return () => off.abort();
  });

  const seen = new Map<string, number>();
  return (
    <ol className="chosen" ref={list}>
      {shown.map((app, i) => {
        // The same target twice is allowed, so tell the copies apart.
        const copy = seen.get(app.target) ?? 0;
        seen.set(app.target, copy + 1);
        return (
          <li key={`${app.target}/${copy}`} className={drag?.to === i ? "held" : undefined}>
            <span className="grip" title="Drag to move" onPointerDown={(event) => grab(event, i)}>
              <Icon name="grip" />
            </span>
            <Thumb app={app} />
            <span className="name" title={app.name}>
              {app.name}
            </span>
            <Button className="mini" data-what="up" aria-label={`Move ${app.name} up`} off={i === 0} onClick={() => step(i, -1, "up")}>
              <Icon name="up" />
            </Button>
            <Button className="mini" data-what="down" aria-label={`Move ${app.name} down`} off={i === shown.length - 1} onClick={() => step(i, 1, "down")}>
              <Icon name="down" />
            </Button>
            <Button
              className="mini"
              data-what="remove"
              aria-label={`Remove ${app.name}`}
              onClick={() => {
                next.current = { index: i, what: "remove" };
                onRemove(i);
              }}
            >
              <Icon name="close" />
            </Button>
          </li>
        );
      })}
    </ol>
  );
};

type AddProps = { apps: AppItem[]; full: boolean; onAdd: (app: AppItem) => void };

const Find = ({ apps, full, onAdd, finder: { found, looking, look } }: AddProps & { finder: FoundApps }) => {
  const [search, setSearch] = useState("");
  const list = useRef<HTMLUListElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const next = useRef<number | null>(null);
  const matches = useMemo(() => {
    const have = new Set(apps.map((app) => app.target));
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    return (found?.apps ?? []).filter(({ name, target }) => !have.has(target) && words.every((word) => name.toLowerCase().includes(word)));
  }, [apps, found, search]);

  // The button that was pressed has left the list, so go on from the one that took its place.
  useEffect(() => {
    if (next.current === null) return;
    const buttons = list.current?.querySelectorAll("button");
    (buttons?.[Math.min(next.current, buttons.length - 1)] ?? field.current)?.focus();
    next.current = null;
  }, [matches]);

  if (!found)
    return looking ? (
      <div className="looking">
        <Loader variant="dots" size="sm" cell={2} label="" role="presentation" />
        <p role="status">Looking for your games and apps…</p>
      </div>
    ) : (
      <div className="looking">
        <p role="status">Couldn’t look for your games and apps.</p>
        <Button onClick={() => void look()}>Look again</Button>
      </div>
    );
  return (
    <>
      <input
        ref={field}
        type="search"
        value={search}
        onChange={(event) => setSearch(event.target.value)}
        placeholder="Search your games and apps"
        aria-label="Search your games and apps"
        autoComplete="off"
        spellCheck={false}
      />
      <p className="sr-only" role="status">
        {search && `${matches.length} found`}
      </p>
      {matches.length ? (
        <ul className="found" ref={list}>
          {matches.map((app, i) => (
            <li key={app.target}>
              <span className="name" title={app.name}>
                {app.name}
              </span>
              <Button
                aria-label={`Add ${app.name}`}
                off={full}
                onClick={() => {
                  next.current = i;
                  onAdd(app);
                }}
              >
                Add
              </Button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="small">{search ? "Nothing by that name. You can add it by its path below." : "Everything on this PC is already on your dashboard."}</p>
      )}
    </>
  );
};

const PATH = /^([a-z]:[\\/]|\\\\[^\\]+\\)/i;
const LINK = /^[a-z][a-z0-9+.-]+:\S+/i;

/** What to call it when the name is left empty: "game" for C:\Games\game.exe, "example.com" for a web address. */
const nameFor = (target: string) => {
  if (PATH.test(target)) return target.split(/[\\/]/).filter(Boolean).pop()!.replace(/\.[^.]+$/, "");
  return target.replace(/^[a-z][a-z0-9+.-]+:\/*(www\.)?/i, "").split(/[/?#]/)[0] || target;
};

const Other = ({ apps, full, onAdd }: AddProps) => {
  const [open, setOpen] = useState(false);
  const [target, setTarget] = useState("");
  const [name, setName] = useState("");
  const [wrong, setWrong] = useState("");
  const field = useRef<HTMLInputElement>(null);

  const add = (event: FormEvent) => {
    event.preventDefault();
    if (full) return;
    const clean = target.trim().replace(/^"(.*)"$/, "$1");
    const problem = !clean
      ? "Fill in a path or an address."
      : !PATH.test(clean) && !LINK.test(clean)
        ? "Use a full path, like C:\\Games\\game.exe, or an address that starts with https:// or steam://"
        : apps.some((app) => app.target.toLowerCase() === clean.toLowerCase())
          ? "That one is already on your dashboard."
          : "";
    setWrong(problem);
    field.current?.focus();
    if (problem) return;
    onAdd({ name: name.trim() || nameFor(clean), target: clean });
    setTarget("");
    setName("");
  };

  return (
    <>
      <Button className="more" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name={open ? "none" : "plus"} />
        Add something else
      </Button>
      {open && (
        <form className="other" onSubmit={add} noValidate>
          <label>
            Path or web address
            <input
              ref={field}
              autoFocus
              value={target}
              onChange={(event) => setTarget(event.target.value)}
              placeholder="C:\Games\game.exe"
              aria-invalid={wrong ? true : undefined}
              aria-describedby="other-wrong"
              autoComplete="off"
              spellCheck={false}
            />
          </label>
          <label>
            Name, if you want a different one
            <input value={name} onChange={(event) => setName(event.target.value)} maxLength={80} autoComplete="off" />
          </label>
          <p id="other-wrong" className="wrong" role="alert">
            {wrong}
          </p>
          <Button type="submit" off={full}>
            Add to dashboard
          </Button>
        </form>
      )}
    </>
  );
};

export const Apps = ({ apps, settled, finder, change }: { apps: AppItem[]; settled: boolean; finder: FoundApps; change: Change }) => {
  /** What just happened, and the list to go back to. */
  const [note, setNote] = useState<{ text: string; wrong?: boolean; undo?: AppItem[] } | null>(null);
  const timer = useRef(0);
  const full = apps.length >= MAX_APPS;

  const save = async (next: AppItem[], text: string, undo?: AppItem[]) => {
    clearTimeout(timer.current);
    const wrong = await change("apps", next, { apps: next });
    clearTimeout(timer.current);
    setNote(wrong ? { text: wrong, wrong: true } : { text, undo });
    if (!wrong) timer.current = window.setTimeout(() => setNote(null), undo ? 10000 : 4000);
  };
  const add = (app: AppItem) => void save([...apps, { name: app.name, target: app.target }], `Added ${app.name}`);

  return (
    <Tile
      id="apps"
      title="Your apps"
      about="The big keys on your dashboard, in this order. Changes save by themselves."
      side={
        <div className="note">
          <span role="status" className={note?.wrong ? "wrong" : undefined}>
            {note?.text}
          </span>
          {note?.undo && <Button onClick={() => void save(note.undo!, "Put back")}>Undo</Button>}
        </div>
      }
    >
      <div className="apps">
        <div>
          {apps.length ? (
            <Chosen
              apps={apps}
              settled={settled}
              onMove={(from, to) => void save(move(apps, from, to), `${apps[from].name} is now ${to + 1} of ${apps.length}`)}
              onRemove={(i) => void save(apps.filter((_, at) => at !== i), `Removed ${apps[i].name}`, apps)}
            />
          ) : (
            <p className="empty">No keys yet. Add a game or app and it shows up on your dashboard right away.</p>
          )}
          {full && <p className="small">That’s all {MAX_APPS} keys used. Remove one to add another.</p>}
        </div>
        <div>
          <h3>Add a game or app</h3>
          <Find apps={apps} full={full} onAdd={add} finder={finder} />
          <Other apps={apps} full={full} onAdd={add} />
        </div>
      </div>
    </Tile>
  );
};
