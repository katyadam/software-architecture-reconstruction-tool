import { readFileSync } from 'fs';
import { join, relative } from 'path';
import { extractModuleRecord } from './amd';
import { checkFile } from './checks';
import { extractCallEdges } from './edges';
import { collectJsFiles } from './walker';
import type { JsCallGraphOutcome } from './protocol';

function run(): void {
  const args = process.argv.slice(2);
  let sourceDir: string | undefined;

  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--source-dir' && i + 1 < args.length) {
      sourceDir = args[++i];
    }
  }

  if (!sourceDir) {
    process.stderr.write('Usage: node index.js --source-dir <dir>\n');
    process.exit(2);
  }

  const outcome: JsCallGraphOutcome = {
    schema_version: 1,
    provider_id: 'js-typescript',
    status: 'ok',
    source_root: sourceDir,
    edges: [],
    modules: [],
    violations: [],
    diagnostics: [],
  };

  try {
    const files = collectJsFiles(sourceDir);

    for (const file of files) {
      let code: string;
      try {
        code = readFileSync(file, 'utf-8');
      } catch (e) {
        outcome.diagnostics.push(`read error: ${file}: ${(e as Error).message}`);
        continue;
      }
      const rel = relative(sourceDir, file).replace(/\\/g, '/');
      const record = extractModuleRecord(code, file, rel);
      if (record) {
        outcome.modules.push(record);
      }
      outcome.violations.push(...checkFile(code, file).map((v) => ({
        ...v,
        sourcePath: rel,
      })));
    }

    for (const record of outcome.modules) {
      const absPath = join(sourceDir, record.sourcePath);
      let code: string;
      try {
        code = readFileSync(absPath, 'utf-8');
      } catch (e) {
        outcome.diagnostics.push(`read error: ${absPath}: ${(e as Error).message}`);
        continue;
      }
      outcome.edges.push(...extractCallEdges(code, absPath, record));
    }
  } catch (e) {
    outcome.status = 'failed';
    outcome.diagnostics.push(`fatal: ${(e as Error).message}`);
  }

  process.stdout.write(JSON.stringify(outcome) + '\n');
  if (outcome.status === 'failed') {
    process.exit(1);
  }
}

run();
