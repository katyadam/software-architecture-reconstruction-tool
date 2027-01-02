import { readdirSync, statSync } from 'fs';
import { extname, join } from 'path';

const SKIP_DIRS = new Set([
  'node_modules', '.git', 'test', 'tests', 'dist', 'build', 'coverage', 'target',
]);

export function collectJsFiles(dir: string): string[] {
  const results: string[] = [];

  function walk(current: string): void {
    let entries: string[];
    try {
      entries = readdirSync(current);
    } catch {
      return;
    }
    for (const entry of entries) {
      if (entry.startsWith('.')) continue;
      const full = join(current, entry);
      try {
        const stat = statSync(full);
        if (stat.isDirectory()) {
          if (!SKIP_DIRS.has(entry)) {
            walk(full);
          }
        } else if (extname(entry) === '.js' && !entry.endsWith('.min.js')) {
          results.push(full);
        }
      } catch {
        continue;
      }
    }
  }

  walk(dir);
  return results;
}
