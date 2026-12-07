import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

export default function setup(): void {
  const distDir = path.resolve(process.cwd(), 'dist');
  if (!fs.existsSync(path.join(distDir, 'index.html'))) {
    const astroBin = path.resolve(process.cwd(), 'node_modules/astro/bin/astro.mjs');
    execFileSync(process.execPath, [astroBin, 'build'], { stdio: 'inherit' });
  }
}
