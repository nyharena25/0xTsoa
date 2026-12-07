/**
 * Deterministic builders for Static Registry API v1 (docs/REGISTRY-API-V1.md).
 * Emits byte-identical JSON and SHA-256 manifests across CI and Vercel builds.
 */
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import type { ConfigData } from './schema';
import { installDifficulty, installTier, type InstallDifficulty, type InstallTier } from './install';
import { getVotesForConfig } from './votes';
import { getStarsForConfig } from './stats';
import { SITE_URL, withBase } from '../../site.config';

export interface RegistryEntryInput {
  id: string;
  data: ConfigData;
}

export interface ApiV1IndexEntry {
  id: string;
  name: string;
  author: {
    name: string;
    github: string;
    verified: boolean;
  };
  summary: string;
  license: string;
  category: ConfigData['category'];
  wm: ConfigData['wm'];
  distros: ConfigData['distros'];
  themeStyle: ConfigData['themeStyle'];
  displayServer: ConfigData['displayServer'];
  tags: string[];
  source: {
    repo: string;
    ref: string;
  };
  version: string | null;
  updatedAt: string;
  tier: InstallTier | null;
  difficulty: InstallDifficulty | null;
  installReviewed: boolean;
  votes: number;
  stars: number;
  configPath: string;
  configSha256: string;
}

export interface ApiV1Index {
  apiVersion: 1;
  registry: string;
  count: number;
  entries: ApiV1IndexEntry[];
}

export function sha256Hex(content: string | Buffer): string {
  return crypto.createHash('sha256').update(content).digest('hex');
}

/** Canonical, deterministic JSON representation for `/configs/<author>/<slug>/config.json`. */
export function canonicalConfigJson(data: ConfigData): string {
  return `${JSON.stringify(data, null, 2)}\n`;
}

export function configJsonPath(id: string): string {
  return withBase(`/configs/${id}/config.json`);
}

/** Deterministic ASCII sort so build outputs never vary by filesystem readdir order. */
export function sortById<T extends { id: string }>(items: readonly T[]): T[] {
  return [...items].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
}

export function buildApiV1Index(entries: readonly RegistryEntryInput[], registryUrl: string = SITE_URL): ApiV1Index {
  const sorted = sortById(entries);
  const mapped: ApiV1IndexEntry[] = sorted.map(({ id, data }) => {
    const canonical = canonicalConfigJson(data);
    return {
      id,
      name: data.name,
      author: {
        name: data.author.name,
        github: data.author.github,
        verified: Boolean(data.author.verified),
      },
      summary: data.summary,
      license: data.license,
      category: data.category,
      wm: data.wm,
      distros: data.distros,
      themeStyle: data.themeStyle,
      displayServer: data.displayServer,
      tags: data.tags,
      source: {
        repo: data.source.repo,
        ref: data.source.ref,
      },
      version: data.version ?? null,
      updatedAt: data.updatedAt,
      tier: installTier(data),
      difficulty: installDifficulty(data),
      installReviewed: Boolean(data.review?.installReviewed),
      votes: getVotesForConfig(id),
      stars: getStarsForConfig(id),
      configPath: configJsonPath(id),
      configSha256: sha256Hex(canonical),
    };
  });

  return {
    apiVersion: 1,
    registry: registryUrl.replace(/\/$/, ''),
    count: mapped.length,
    entries: mapped,
  };
}

export function serializeApiV1Index(entries: readonly RegistryEntryInput[], registryUrl: string = SITE_URL): string {
  return `${JSON.stringify(buildApiV1Index(entries, registryUrl), null, 2)}\n`;
}

/** Reads and deterministically serializes `registry/packages.json`. */
export function loadPackagesJson(repoRoot: string = process.cwd()): string {
  const file = path.resolve(repoRoot, 'registry/packages.json');
  const parsed = JSON.parse(fs.readFileSync(file, 'utf-8'));
  return `${JSON.stringify(parsed, null, 2)}\n`;
}

/**
 * Standard `sha256sum`-compatible manifest covering `/api/v1/index.json`,
 * `/api/v1/packages.json`, and every `/configs/<author>/<slug>/config.json`.
 */
export function buildManifestSha256(
  entries: readonly RegistryEntryInput[],
  registryUrl: string = SITE_URL,
  repoRoot: string = process.cwd(),
): string {
  const rows: { path: string; sha256: string }[] = [
    { path: withBase('/api/v1/index.json'), sha256: sha256Hex(serializeApiV1Index(entries, registryUrl)) },
    { path: withBase('/api/v1/packages.json'), sha256: sha256Hex(loadPackagesJson(repoRoot)) },
  ];

  for (const { id, data } of sortById(entries)) {
    rows.push({
      path: configJsonPath(id),
      sha256: sha256Hex(canonicalConfigJson(data)),
    });
  }

  rows.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  return `${rows.map((r) => `${r.sha256}  ${r.path}`).join('\n')}\n`;
}
