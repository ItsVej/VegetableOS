import { useState } from "react";
import { Button } from "./ui/button";

export interface DesktopConnectionGuideProps {
  workspaceName: string;
}

export function DesktopConnectionGuide({ workspaceName }: DesktopConnectionGuideProps) {
  const [copiedHost, setCopiedHost] = useState(false);
  const [copiedInstall, setCopiedInstall] = useState(false);
  const [copiedUninstall, setCopiedUninstall] = useState(false);
  const [clipboardError, setClipboardError] = useState("");

  if (!/^[a-z]([a-z0-9-]{0,38}[a-z0-9])?$/.test(workspaceName)) {
    return (
      <p role="alert">
        This workspace name cannot be used in a setup command. Refresh Workspaces and check the selected
        workspace.
      </p>
    );
  }

  const installCmd = `veg workspace ssh-config ${workspaceName} --write`;
  const uninstallCmd = `veg workspace ssh-config ${workspaceName} --uninstall`;
  const hostAlias = `veg-workspace-${workspaceName}`;

  const copyText = async (text: string, setCopied: (v: boolean) => void) => {
    setClipboardError("");
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setClipboardError("Could not copy automatically. Select the text to copy manually.");
    }
  };

  return (
    <div className="client-connection-guide my-3 space-y-3 text-sm">
      <p className="text-muted-foreground">
        Workspaces run in isolated virtual machines on your hardware and are operated using supported desktop
        clients (such as T3 Code or terminal SSH) on your preparation computer, rather than inside this
        browser window.
      </p>

      <div className="p-3 bg-muted/20 border rounded space-y-1.5 text-xs">
        <p className="font-semibold text-foreground">Prerequisites on your preparation computer:</p>
        <ul className="list-disc list-inside text-muted-foreground space-y-0.5">
          <li>
            The <code>veg</code> CLI and <code>cloudflared</code> installed.
          </li>
          <li>Your owner SSH key available in your SSH agent or default key path.</li>
          <li>The hub SSH entry from setup, or the public SSH block printed on your preparation computer.</li>
        </ul>
      </div>

      <ol className="list-decimal list-inside space-y-3">
        <li>
          <span className="font-medium">Install workspace SSH configuration:</span>
          <p className="text-xs text-muted-foreground mt-0.5 mb-1.5">
            Run this command in the terminal on your preparation computer to add the workspace host alias to{" "}
            <code>~/.ssh/config</code>:
          </p>
          <div className="flex items-center gap-2 flex-wrap">
            <code className="text-xs bg-muted px-2 py-1 rounded font-mono break-all">{installCmd}</code>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => copyText(installCmd, setCopiedInstall)}
            >
              {copiedInstall ? "Copied" : "Copy command"}
            </Button>
          </div>
          <p className="text-xs text-amber-600 dark:text-amber-400 mt-1">
            Note: Successful CLI output means the configuration was safely installed in{" "}
            <code>~/.ssh/config</code>, and the pinned T3 Code 0.1.6 server was transferred over SSH. Use
            desktop version 0.1.6; other versions may try a blocked guest download.
          </p>
        </li>

        <li>
          <span className="font-medium">Connect using T3 Code in SSH mode:</span>
          <p className="text-xs text-muted-foreground mt-0.5 mb-1.5">
            Open T3 Code, choose Remote / SSH connection, and select host:
          </p>
          <code className="text-xs bg-muted px-2 py-1 rounded font-mono font-bold block w-fit mb-1.5">
            {hostAlias}
          </code>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => copyText(hostAlias, setCopiedHost)}
          >
            {copiedHost ? "Host copied" : "Copy host"}
          </Button>
        </li>

        <li>
          <span className="font-medium">First SSH host trust and Access verification:</span>
          <ul className="list-disc list-inside text-xs text-muted-foreground mt-0.5 space-y-1 pl-2">
            <li>
              If Cloudflare Access prompts in a browser window, complete authentication with your owner email.
            </li>
            <li>
              During the configuration command, compare the hub’s first SSH fingerprint with the matching
              algorithm and SHA-256 fingerprint on its physical console greeting. If it is unavailable or does
              not match, cancel the connection.
            </li>
            <li>
              <strong>Workspace identity is separate:</strong> The workspace VM has its own SSH key. The hub
              fingerprint does not verify it. Verify the guest key through the trusted node/vsock procedure in
              the{" "}
              <a
                className="underline"
                href="https://github.com/ItsVej/VegetableOS/blob/master/docs/runbooks/t3-code.md#owner-setup"
              >
                VegetableOS connection runbook
              </a>{" "}
              before accepting it. This step still requires trusted operator access.
            </li>
            <li>
              <strong>Security rule:</strong> Never disable SSH host-key checking, never silently accept a
              changed fingerprint, and never forward SSH agents or copy owner private keys into guests.
            </li>
          </ul>
        </li>

        <li>
          <span className="font-medium">Verify connection with harmless first work:</span>
          <p className="text-xs text-muted-foreground mt-0.5 mb-1.5">
            After connecting, select the workspace directory <code>/workspace</code>. Start with a read-only
            request such as:
          </p>
          <blockquote className="text-xs border-l-2 pl-2 italic text-foreground bg-muted/10 py-1 my-1">
            &ldquo;list files and summarize this workspace without changing files&rdquo;
          </blockquote>
          <p className="text-xs text-muted-foreground mt-1">
            Do not enter guest model, GitHub, SSH, or cloud credentials into the VM. Keep owner credentials on
            the preparation computer or in the appropriate VegetableOS host service, never pasted into the
            workspace.
          </p>
        </li>
      </ol>

      <div className="pt-2 border-t text-xs text-muted-foreground space-y-1">
        <details>
          <summary className="cursor-pointer font-medium hover:text-foreground">
            Uninstall configuration when finished
          </summary>
          <div className="pt-1.5 space-y-1">
            <p>To safely remove this workspace host entry from your SSH config later, run:</p>
            <div className="flex items-center gap-2 flex-wrap">
              <code className="bg-muted px-2 py-1 rounded font-mono break-all">{uninstallCmd}</code>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => copyText(uninstallCmd, setCopiedUninstall)}
              >
                {copiedUninstall ? "Copied" : "Copy uninstall command"}
              </Button>
            </div>
          </div>
        </details>

        {clipboardError && (
          <p role="alert" className="text-destructive font-medium">
            {clipboardError}
          </p>
        )}

        <div className="pt-2 space-y-0.5">
          <p className="font-medium text-foreground">Official T3 Code Documentation:</p>
          <ul className="list-disc list-inside space-y-0.5">
            <li>
              <a
                href="https://github.com/pingdotgg/t3code/blob/main/docs/user/install.md"
                target="_blank"
                rel="noreferrer"
                className="underline hover:text-foreground"
              >
                T3 Code Install Guide
              </a>
            </li>
            <li>
              <a
                href="https://github.com/pingdotgg/t3code/blob/main/docs/user/remote-access.md"
                target="_blank"
                rel="noreferrer"
                className="underline hover:text-foreground"
              >
                T3 Code Remote Access Guide
              </a>
            </li>
            <li>
              <a
                href="https://github.com/pingdotgg/t3code/releases/tag/v0.1.6"
                target="_blank"
                rel="noreferrer"
                className="underline hover:text-foreground"
              >
                T3 Code Release v0.1.6
              </a>
            </li>
          </ul>
        </div>
      </div>
    </div>
  );
}
