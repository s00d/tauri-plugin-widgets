// Compile a type fixture with the TypeScript API: its diagnostics (optionally with every
// `@ts-expect-error` removed, to read the errors they hide) and its declaration output.
import { dirname, join } from "node:path";
import ts from "typescript";

function config(project: string): ts.ParsedCommandLine {
  const file = join(project, "tsconfig.json");
  const read = ts.readConfigFile(file, ts.sys.readFile);
  return ts.parseJsonConfigFileContent(read.config, ts.sys, dirname(file));
}

/** `L<line>: TS<code> <first line>` for each error in `fileName`, directives removed. */
export function hiddenErrors(project: string, fileName: string): { line: number; text: string }[] {
  const cfg = config(project);
  const target = join(project, fileName);
  const host = ts.createCompilerHost(cfg.options);
  const getSourceFile = host.getSourceFile;
  host.getSourceFile = (name, lang, ...rest) => {
    if (name !== target) return getSourceFile.call(host, name, lang, ...rest);
    const text = ts.sys.readFile(name)!.replaceAll("// @ts-expect-error", "// expect-error");
    return ts.createSourceFile(name, text, lang);
  };
  const program = ts.createProgram(cfg.fileNames, cfg.options, host);
  return ts
    .getPreEmitDiagnostics(program)
    .filter((d) => d.file?.fileName === target)
    .map((d) => {
      const line = d.file!.getLineAndCharacterOfPosition(d.start!).line + 1;
      const first = ts.flattenDiagnosticMessageText(d.messageText, "\n").split("\n")[0];
      return { line, text: `TS${d.code} ${first}` };
    });
}

/** Lines that hold `// @ts-expect-error` (1-based) and the note after it. */
export function directives(source: string): { line: number; note: string }[] {
  return source
    .split("\n")
    .map((l, i) => ({ line: i + 1, m: /\/\/ @ts-expect-error\s*(.*)$/.exec(l) }))
    .filter((x) => x.m)
    .map((x) => ({ line: x.line, note: x.m![1] }));
}

/** `.d.ts` text of `entry` and everything it imports from the package source. */
export function declarations(entry: string, compilerOptions: ts.CompilerOptions): Map<string, string> {
  const out = new Map<string, string>();
  const program = ts.createProgram([entry], {
    ...compilerOptions,
    declaration: true,
    emitDeclarationOnly: true,
    noEmit: false,
    skipLibCheck: true,
  });
  program.emit(undefined, (name, text) => out.set(name, text));
  return out;
}
