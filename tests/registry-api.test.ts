import fs from 'node:fs';
import { describe, it, expect } from 'vitest';
import {
  configSchema,
  isProtectedHomePath,
  isSafeHomeTarget,
  isSafeRepoRelativePath,
  repoPathsInSteps,
  type ConfigData,
} from '../src/lib/schema';
import { classifyCommand } from '../src/lib/commands';
import { lintInstallSteps } from '../src/lib/install-lint';
import { buildInstallScript, effectiveInstallSteps, installTier } from '../src/lib/install';
import {
  buildApiV1Index,
  buildManifestSha256,
  canonicalConfigJson,
  loadPackagesJson,
  serializeApiV1Index,
  sha256Hex,
} from '../src/lib/registry-api';

const BASE_CONFIG = {
  name: 'Declarative Hyprland Setup',
  author: { name: 'alice', github: 'alice' },
  lang: 'en' as const,
  summary: 'Minimal reproducible Hyprland dotfiles using Schema v1.1 deploy.',
  license: 'MIT',
  updatedAt: '2026-12-07',
  distros: ['arch', 'fedora'] as const,
  category: 'dotfiles' as const,
  wm: 'hyprland' as const,
  themeStyle: 'minimalist' as const,
  displayServer: 'wayland' as const,
  tags: ['waybar', 'kitty'],
  screenshots: [{ url: '/screenshots/fallback-terminal.svg', alt: 'Preview capture' }],
  source: {
    repo: 'https://github.com/alice/dots',
    ref: 'a'.repeat(40),
    readme: 'README.md',
  },
};

describe('Schema v1.1 declarative deploy block', () => {
  it('accepts a deploy-only config without install.steps and synthesizes install.sh', () => {
    const parsed = configSchema.safeParse({
      ...BASE_CONFIG,
      deploy: {
        strategy: 'copy',
        mappings: [
          { from: 'config/hypr', to: '~/.config/hypr' },
          { from: 'scripts/launch.sh', to: '~/.local/bin/launch.sh', executable: true },
        ],
        packages: {
          common: ['hyprland', 'waybar'],
          fedora: ['jetbrains-mono-fonts-all'],
        },
        reload: ['hyprctl reload'],
      },
    });
    expect(parsed.success, JSON.stringify(parsed.error?.issues)).toBe(true);
    const data = parsed.data as ConfigData;

    expect(installTier(data)).toBe(1);
    expect(repoPathsInSteps(data)).toEqual(['config/hypr', 'scripts/launch.sh']);

    const steps = effectiveInstallSteps(data);
    expect(steps.map((s) => s.id)).toEqual(['deps', 'dotfiles', 'reload']);
    const script = buildInstallScript(data, 'alice/hypr-dots');
    expect(script).toContain('oxt_copy');
    expect(script).toContain('oxt_reload');
  });

  it('rejects protected home targets, traversal paths, and arbitrary reload commands', () => {
    expect(isProtectedHomePath('~/.ssh/config')).toBe(true);
    expect(isProtectedHomePath('~/.config/0xtsoa/credentials.toml')).toBe(true);
    expect(isProtectedHomePath('~/.config/hypr/hyprland.conf')).toBe(false);

    expect(isSafeRepoRelativePath('../etc/passwd')).toBe(false);
    expect(isSafeRepoRelativePath('/abs/path')).toBe(false);
    expect(isSafeRepoRelativePath('config/hypr')).toBe(true);

    expect(isSafeHomeTarget('~/.ssh/authorized_keys')).toBe(false);
    expect(isSafeHomeTarget('~/.config/../etc/passwd')).toBe(false);
    expect(isSafeHomeTarget('/etc/hypr')).toBe(false);
    expect(isSafeHomeTarget('~/.config/hypr')).toBe(true);

    const badTarget = configSchema.safeParse({
      ...BASE_CONFIG,
      deploy: { mappings: [{ from: 'ssh/config', to: '~/.ssh/config' }] },
    });
    expect(badTarget.success).toBe(false);

    const badReload = configSchema.safeParse({
      ...BASE_CONFIG,
      deploy: {
        mappings: [{ from: 'config/hypr', to: '~/.config/hypr' }],
        reload: ['rm -rf ~'],
      },
    });
    expect(badReload.success).toBe(false);
  });

  it('classifies tiers accurately across Tier 1, Tier 2, Tier 3, and resource entries', () => {
    const tier1 = configSchema.parse({
      ...BASE_CONFIG,
      install: {
        steps: [
          {
            id: 'deps',
            title: 'Clone',
            commands: [
              'git clone --filter=blob:none https://github.com/alice/dots ~/dots',
              'git -C ~/dots checkout {{ref}}',
            ],
          },
          { id: 'dotfiles', title: 'Copy', commands: ['cp -r ~/dots/hypr ~/.config/'] },
        ],
      },
    });
    expect(installTier(tier1)).toBe(1);

    const tier2 = configSchema.parse({
      ...BASE_CONFIG,
      install: {
        steps: [{ id: 'dotfiles', title: 'Apply', commands: ['gsettings set org.gnome.desktop.interface gtk-theme Nordic'] }],
      },
    });
    expect(installTier(tier2)).toBe(2);

    const tier3 = configSchema.parse({
      ...BASE_CONFIG,
      install: {
        steps: [
          {
            id: 'deps',
            title: 'Run upstream',
            commands: [
              'git clone --filter=blob:none https://github.com/alice/dots ~/dots',
              'git -C ~/dots checkout {{ref}}',
              'cd ~/dots',
              './install.sh',
            ],
          },
        ],
      },
    });
    expect(installTier(tier3)).toBe(3);

    const resource = configSchema.parse({ ...BASE_CONFIG, category: 'resource' });
    expect(installTier(resource)).toBeNull();
  });
});

describe('Static Registry API v1 & Manifest Integrity', () => {
  it('builds deterministic index.json and matching manifest.sha256', () => {
    const entryA = configSchema.parse({
      ...BASE_CONFIG,
      deploy: { mappings: [{ from: 'config/hypr', to: '~/.config/hypr' }] },
    });
    const entryB = configSchema.parse({
      ...BASE_CONFIG,
      name: 'Awesome Reading List',
      category: 'resource',
    });

    const entries = [
      { id: 'zeta/list', data: entryB },
      { id: 'alice/hypr-dots', data: entryA },
    ];

    const index = buildApiV1Index(entries, 'https://0xtsoa.dev');
    expect(index.apiVersion).toBe(1);
    expect(index.count).toBe(2);
    expect(index.entries.map((e) => e.id)).toEqual(['alice/hypr-dots', 'zeta/list']);
    expect(index.entries[0].configSha256).toBe(sha256Hex(canonicalConfigJson(entryA)));

    const manifest = buildManifestSha256(entries, 'https://0xtsoa.dev');
    const lines = manifest.trim().split('\n');
    expect(lines).toHaveLength(4);
    expect(manifest).toContain(`${sha256Hex(serializeApiV1Index(entries, 'https://0xtsoa.dev'))}  /api/v1/index.json`);
    expect(manifest).toContain(`${sha256Hex(loadPackagesJson())}  /api/v1/packages.json`);
    expect(manifest).toContain(`${sha256Hex(canonicalConfigJson(entryA))}  /configs/alice/hypr-dots/config.json`);
  });

  it('loads curated registry/packages.json with valid schema', () => {
    const parsed = JSON.parse(loadPackagesJson()) as { version: number; packages: Record<string, Record<string, string[] | null>> };
    expect(parsed.version).toBe(1);
    expect(Object.keys(parsed.packages).length).toBeGreaterThanOrEqual(40);
    expect(parsed.packages['swaync'].fedora).toEqual(['SwayNotificationCenter']);
    expect(parsed.packages['ttf-jetbrains-mono-nerd'].debian).toEqual(['fonts-jetbrains-mono']);
  });
});

describe('Shared TS/Rust Parity Fixtures', () => {
  it('matches all cases in tests/fixtures/install-lint-cases.json', () => {
    const fixture = JSON.parse(fs.readFileSync('tests/fixtures/install-lint-cases.json', 'utf-8')) as {
      cases: { name: string; commands: string[]; expectedRules: string[] }[];
    };

    for (const tc of fixture.cases) {
      const data = {
        ...BASE_CONFIG,
        install: { steps: [{ id: 'deps' as const, title: 'Test', commands: tc.commands }] },
      } as unknown as ConfigData;
      const errors = lintInstallSteps(data)
        .filter((i) => i.severity === 'error')
        .map((i) => i.rule);
      expect(errors, `Fixture case failed: ${tc.name}`).toEqual(tc.expectedRules);
    }
  });

  it('matches all cases in tests/fixtures/command-classify-cases.json', () => {
    const fixture = JSON.parse(fs.readFileSync('tests/fixtures/command-classify-cases.json', 'utf-8')) as {
      source: { repo: string; ref: string };
      cases: { command: string; expectedKinds: string[] }[];
    };

    for (const tc of fixture.cases) {
      const kinds = classifyCommand(tc.command, {
        source: { ...fixture.source, readme: 'README.md' },
      }).map((a) => a.kind);
      expect(kinds, `Command classify case failed: ${tc.command}`).toEqual(tc.expectedKinds);
    }
  });
});
