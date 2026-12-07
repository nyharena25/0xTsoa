import fs from 'node:fs';
import path from 'node:path';
import { defineConfig } from 'astro/config';
import sitemap from '@astrojs/sitemap';
import mdx from '@astrojs/mdx';
import tailwindcss from '@tailwindcss/vite';
import { SITE_URL, BASE_PATH, ALLOWED_IMAGE_HOSTS, withBase } from './site.config';
import { TOPICS, topicEntries, topicModified, topicPath } from './src/lib/topics';

// Sitemap lastmod per page URL: config pages from updatedAt, topic pages from topicModified,
// guides from their `updated` frontmatter, /docs/ from the latest of those, and the home page and
// catalogue from the latest entry or doc, since they list both.
const lastMod = new Map();
const pageUrl = (p) => new URL(withBase(p), SITE_URL).href;
const configs = [];
const configsDir = path.resolve(process.cwd(), 'configs');
if (fs.existsSync(configsDir)) {
  for (const author of fs.readdirSync(configsDir)) {
    const authorDir = path.join(configsDir, author);
    if (!fs.statSync(authorDir).isDirectory()) continue;
    for (const file of fs.readdirSync(authorDir)) {
      if (!file.endsWith('.json')) continue;
      try {
        const raw = JSON.parse(fs.readFileSync(path.join(authorDir, file), 'utf-8'));
        if (typeof raw.updatedAt === 'string') {
          lastMod.set(pageUrl(`/configs/${author}/${file.replace(/\.json$/, '')}/`), raw.updatedAt);
          configs.push({ data: raw });
        }
      } catch {}
    }
  }
}
const docsDates = [];
for (const topic of TOPICS) {
  const date = topicModified(topic, topicEntries(topic, configs));
  lastMod.set(pageUrl(topicPath(topic.slug)), date);
  docsDates.push(date);
}
const guidesDir = path.resolve(process.cwd(), 'guides');
if (fs.existsSync(guidesDir)) {
  for (const file of fs.readdirSync(guidesDir)) {
    if (!/^[a-z0-9][a-z0-9-]*\.mdx$/.test(file)) continue;
    const text = fs.readFileSync(path.join(guidesDir, file), 'utf-8');
    const updated = text.match(/^updated:\s*['"]?(\d{4}-\d{2}-\d{2})/m)?.[1];
    if (!updated || /^draft:\s*true\b/m.test(text)) continue;
    lastMod.set(pageUrl(topicPath(file.replace(/\.mdx$/, ''))), updated);
    docsDates.push(updated);
  }
}
if (docsDates.length) lastMod.set(pageUrl('/docs/'), docsDates.toSorted((a, b) => a.localeCompare(b)).at(-1));
const latest = [...docsDates, ...configs.map((c) => c.data.updatedAt)].toSorted((a, b) => a.localeCompare(b)).at(-1);
if (latest) {
  lastMod.set(pageUrl('/'), latest);
  lastMod.set(pageUrl('/catalogue/'), latest);
}

export default defineConfig({
  site: SITE_URL,
  base: BASE_PATH || '/',
  trailingSlash: 'always',
  output: 'static',
  // Prism marks code with classes; Shiki's inline styles would be blocked by the CSP below.
  markdown: {
    syntaxHighlight: 'prism',
  },
  integrations: [
    mdx(),
    sitemap({
      filter: (page) =>
        !page.includes('/contribuer') &&
        !page.endsWith('.sh') &&
        !page.endsWith('.txt') &&
        !page.endsWith('.json') &&
        !page.endsWith('.sha256') &&
        !page.endsWith('.minisig'),
      serialize(item) {
        const lastmod = lastMod.get(item.url);
        if (lastmod) {
          item.lastmod = lastmod;
        }
        return item;
      },
    }),
  ],
  vite: {
    plugins: [tailwindcss()],
  },
  image: {
    // github.com/user-attachments URLs redirect to this S3 bucket, and Astro checks the redirect
    // target too: without it those screenshots ship as multi-megabyte originals.
    domains: [...ALLOWED_IMAGE_HOSTS, 'github-production-user-asset-6210df.s3.amazonaws.com'],
  },
  security: {
    csp: {
      directives: [
        "default-src 'self'",
        "img-src 'self' https: data:",
        // Vite inlines small woff2 subsets as data: URIs.
        "font-src 'self' data:",
        // GA4 also sends hits to www.google.com/g/collect, and to doubleclick when Google signals is on.
        "connect-src 'self' https://*.google-analytics.com https://*.analytics.google.com https://www.googletagmanager.com https://www.google.com https://*.g.doubleclick.net",
        // Tag Manager's <noscript> fallback is an iframe.
        "frame-src https://www.googletagmanager.com",
        "object-src 'none'",
        "base-uri 'self'",
        "form-action 'self'",
      ],
      styleDirective: {
        resources: ["'self'", "'unsafe-inline'"],
      },
      scriptDirective: {
        // tagmanager.google.com serves Tag Manager's preview (Tag Assistant) script.
        resources: ["'self'", 'https://www.googletagmanager.com', 'https://tagmanager.google.com'],
      },
    },
  },
});
