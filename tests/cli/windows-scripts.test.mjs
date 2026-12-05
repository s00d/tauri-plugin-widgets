// Windows PowerShell 5.1 reads a BOM-less .ps1 as ANSI: a UTF-8 em dash (E2 80 94) turns into
// a closing quote (0x94 = ”) and the whole script fails to parse. Keep scripts/win ASCII-only.
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const DIR = join(import.meta.dirname, "../../scripts/win");
const FRAGMENT = join(import.meta.dirname, "../../templates/windows-widget/Package.appxmanifest.fragment.xml");

// ADR 0011 I11: host and provider must see one widget_data.json (MSIX AppData write virtualization).
describe("Package.appxmanifest.fragment.xml", () => {
  const xml = readFileSync(FRAGMENT, "utf8");
  const comments = [...xml.matchAll(/<!--([\s\S]*?)-->/g)].map((m) => m[1]).join("\n");
  const active = xml.replace(/<!--[\s\S]*?-->/g, "");

  // Given the fragment merged as is (host in the same package), then it asks for no restricted capability.
  it("declares no restricted capability by default", () => {
    assert.doesNotMatch(active, /unvirtualizedResources|rescap:|desktop6:/);
  });

  // Given the sparse-package setup, then the fragment gives the virtualization opt-out and its capability.
  it("gives the sparse package the write-virtualization opt-out", () => {
    assert.match(comments, /<desktop6:FileSystemWriteVirtualization>disabled<\/desktop6:FileSystemWriteVirtualization>/);
    assert.match(comments, /<rescap:Capability Name="unvirtualizedResources" \/>/);
    assert.match(comments, /xmlns:desktop6[\s\S]*http:\/\/schemas\.microsoft\.com\/appx\/manifest\/desktop\/windows10\/6/);
  });

  // Given the provider built from the template csproj, when the Board activates the manifest's
  // ExeServer, then the exe it names is the one the build produces (AssemblyName + .exe), and the
  // process, which then has package identity, skips the unpackaged bootstrap (else it exits at once).
  // Both seen on the Windows VM: "Error adding your widget", then 0x80070032 from the bootstrapper.
  it("names the exe the csproj builds; the provider runs with package identity", () => {
    const csproj = readFileSync(join(FRAGMENT, "../WidgetProvider/WidgetProvider.csproj"), "utf8");
    const assembly = /<AssemblyName>([^<]+)<\/AssemblyName>/.exec(csproj)?.[1];
    assert.equal(/<com:ExeServer[\s\S]*?Executable="([^"]+)"/.exec(active)?.[1], `${assembly}.exe`);
    assert.match(
      csproj,
      /<WindowsAppSDKBootstrapAutoInitializeOptions_OnPackageIdentity_NoOp>true</,
    );
  });
});

describe("scripts/win PowerShell", () => {
  // Given every .ps1 the VM runs, when read as bytes, then none is outside ASCII.
  it("is ASCII-only", () => {
    for (const f of readdirSync(DIR).filter((n) => n.endsWith(".ps1"))) {
      const bad = [...readFileSync(join(DIR, f))].findIndex((b) => b > 0x7e);
      assert.equal(bad, -1, `${f}: non-ASCII byte at offset ${bad}`);
    }
  });
});
