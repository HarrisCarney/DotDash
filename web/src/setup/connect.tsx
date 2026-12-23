import qrcode from "qrcode-generator";
import { useMemo, useState } from "react";

import { Loader } from "@/components/dithercn/loader";
import { fillStyle } from "@/lib/dither";

import type { Setup } from "./api";
import { Button, Icon, Tile } from "./parts";

/** Blank modules around the code. Scanners need four. */
const QUIET = 4;
const WIDTH = 296;

const Code = ({ text }: { text: string }) => {
  const { path, size } = useMemo(() => {
    const code = qrcode(0, "M");
    code.addData(text);
    code.make();
    const count = code.getModuleCount();
    let d = "";
    for (let y = 0; y < count; y++)
      for (let x = 0; x < count; x++) if (code.isDark(y, x)) d += `M${x + QUIET} ${y + QUIET}h1v1h-1z`;
    return { path: d, size: count + QUIET * 2 };
  }, [text]);
  // Whole pixels per module keep the edges sharp.
  const width = Math.floor(WIDTH / size) * size;
  return (
    <div className="code">
      <svg viewBox={`0 0 ${size} ${size}`} width={width} height={width} shapeRendering="crispEdges" role="img" aria-label="Code to scan with your iPad or phone">
        <path d={path} fill="#000" />
      </svg>
    </div>
  );
};

/** Whether a dashboard is open somewhere, said in words and shown by the dither filling in. */
const Link = ({ connected }: { connected: boolean }) => (
  <div className="link" data-on={connected || undefined}>
    <span className="link-fill" aria-hidden="true" style={fillStyle("gradient", { color: "--ok", cell: 3, edge: "right", from: 1, length: 30, to: 0 })} />
    <span className="link-text" role="status">
      {connected && <Icon name="check" className="good" />}
      {connected ? "Connected" : "Waiting for a device"}
    </span>
    {!connected && <Loader variant="dots" size="sm" cell={2} color="--dim" role="presentation" label="" />}
  </div>
);

export const Connect = ({ pair, connected, publicNetwork, blocked }: Pick<Setup, "pair" | "connected" | "publicNetwork"> & { blocked: boolean }) => {
  const [numbers, setNumbers] = useState(false);
  const [copied, setCopied] = useState("");
  const byName = pair.named !== null && !numbers;
  const address = byName ? pair.named! : pair.address;
  const [site, key] = address.replace(/^http:\/\//, "").split("#");

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(address);
      setCopied("Copied");
    } catch {
      setCopied("Select the address and press Ctrl+C");
    }
    window.setTimeout(() => setCopied(""), 4000);
  };

  return (
    <Tile id="connect" title="Connect your iPad or phone" about="Point its camera at this code. It has to be on the same Wi-Fi as this PC.">
      {blocked && (
        <p className="hint">
          <Icon name="alert" className="warn" />
          <span>Do “Finish setup” first. Until then, Windows may not let your device in.</span>
        </p>
      )}
      {!blocked && !connected && publicNetwork && (
        <div className="hint" role="status">
          <Icon name="alert" className="warn" />
          <div>
            <p>
              Windows treats this network as a public place, so it keeps your device out. If this is your home, open Settings, choose <b>Properties</b> at the top,
              then <b>Private network</b>.
            </p>
            <Button onClick={() => location.assign("ms-settings:network-status")}>Open Settings</Button>
          </div>
        </div>
      )}
      <div className="pair">
        <Code text={address} />
        <div>
          <Link connected={connected} />
          <h3>Or type this address</h3>
          <div className="address">
            <code>
              {site}
              {key && (
                <>
                  <wbr />#{key}
                </>
              )}
            </code>
          </div>
          <div className="actions">
            <Button onClick={copy}>Copy address</Button>
            {pair.named !== null && (
              <Button onClick={() => setNumbers(!numbers)}>{numbers ? "Use the name again" : "Doesn’t open?"}</Button>
            )}
            <span className="quiet" role="status">
              {copied}
            </span>
          </div>
          <p className="small">
            {numbers && pair.named !== null
              ? "This is the same dashboard by its number address, which works when a network doesn’t pass names on. The code above has changed too. "
              : byName && `Your device remembers this PC, so next time ${site.replace(/\/$/, "")} is enough. `}
            The part after # is your key. Only share it with people who may control this PC.
          </p>
        </div>
      </div>
    </Tile>
  );
};
