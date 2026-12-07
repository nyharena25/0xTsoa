import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { BRAND_ASSETS, APP_SCREENSHOTS, HOME_SHOWCASE_SCREENSHOTS, absoluteAssetUrl } from '../src/lib/media-assets';
import { SITE_URL } from '../site.config';

describe('Published Logo & Direct App Screenshot URLs', () => {
  const publicDir = path.resolve(process.cwd(), 'public');
  const distDir = path.resolve(process.cwd(), 'dist');

  it('publishes every brand asset and app screenshot file (.png, .jpg, .webp, .svg) in public/ and dist/', () => {
    for (const asset of BRAND_ASSETS) {
      const publicPath = path.join(publicDir, asset.path.replace(/^\//, ''));
      const distPath = path.join(distDir, asset.path.replace(/^\//, ''));
      expect(fs.existsSync(publicPath), `Missing public brand asset: ${asset.path}`).toBe(true);
      expect(fs.statSync(publicPath).size, `Empty public brand asset: ${asset.path}`).toBeGreaterThan(0);
      expect(fs.existsSync(distPath), `Missing built brand asset: ${asset.path}`).toBe(true);

      if (asset.webpPath) {
        const publicWebp = path.join(publicDir, asset.webpPath.replace(/^\//, ''));
        const distWebp = path.join(distDir, asset.webpPath.replace(/^\//, ''));
        expect(fs.existsSync(publicWebp), `Missing public WebP brand asset: ${asset.webpPath}`).toBe(true);
        expect(fs.existsSync(distWebp), `Missing built WebP brand asset: ${asset.webpPath}`).toBe(true);
      }
    }

    expect(APP_SCREENSHOTS.length).toBeGreaterThanOrEqual(12);
    for (const shot of APP_SCREENSHOTS) {
      for (const rel of [shot.jpgPath, shot.webpPath]) {
        const publicFile = path.join(publicDir, rel.replace(/^\//, ''));
        const distFile = path.join(distDir, rel.replace(/^\//, ''));
        expect(fs.existsSync(publicFile), `Missing public screenshot: ${rel}`).toBe(true);
        expect(fs.statSync(publicFile).size, `Empty screenshot: ${rel}`).toBeGreaterThan(1000);
        expect(fs.existsSync(distFile), `Missing built screenshot: ${rel}`).toBe(true);
      }
    }
  });

  it('exposes the published logo and direct app screenshot URLs directly in the rendered homepage HTML and JSON-LD', () => {
    const homeHtml = fs.readFileSync(path.join(distDir, 'index.html'), 'utf-8');

    // Head metadata for logo and media manifest
    expect(homeHtml).toContain(`property="og:logo" content="${SITE_URL}/logo.png"`);
    expect(homeHtml).toContain(`href="${SITE_URL}/media.json"`);

    // Rendered DOM exposes direct logo.png / logo.webp and direct app screenshot .jpg / .webp paths
    expect(homeHtml).toContain('src="/logo.png"');
    expect(homeHtml).toContain('srcset="/logo.webp"');
    expect(homeHtml).toContain(`href="${SITE_URL}/logo.png"`);

    for (const shot of HOME_SHOWCASE_SCREENSHOTS) {
      expect(homeHtml).toContain(`src="${shot.jpgPath}"`);
      expect(homeHtml).toContain(`srcset="${shot.webpPath}"`);
      expect(homeHtml).toContain(`href="${absoluteAssetUrl(shot.jpgPath)}"`);
    }

    // Structured data includes ImageObject for Organization.logo and SoftwareApplication.screenshot
    const jsonLdMatches = [...homeHtml.matchAll(/<script\b[^>]*type=["']application\/ld\+json["'][^>]*>([\s\S]*?)<\/script>/gi)];
    expect(jsonLdMatches.length).toBeGreaterThanOrEqual(1);
    const graph = JSON.parse(jsonLdMatches[0][1])['@graph'] as Array<Record<string, unknown>>;

    const org = graph.find((n) => n['@type'] === 'Organization');
    expect((org?.logo as Record<string, unknown>)?.['@type']).toBe('ImageObject');
    expect((org?.logo as Record<string, unknown>)?.url).toBe(`${SITE_URL}/logo.png`);

    const app = graph.find((n) => n['@type'] === 'SoftwareApplication');
    const screenshots = app?.screenshot as Array<Record<string, unknown>>;
    expect(Array.isArray(screenshots)).toBe(true);
    expect(screenshots.length).toBe(HOME_SHOWCASE_SCREENSHOTS.length);
    for (const item of screenshots) {
      expect(item['@type']).toBe('ImageObject');
      expect(String(item.url)).toMatch(/^https:\/\/0xtsoa\.dev\/media\/screenshots\/.*\.jpg$/);
    }
  });

  it('builds /media/ with all logos, all 12 screenshots, embeddable badges, and ImageGallery JSON-LD', () => {
    const mediaHtml = fs.readFileSync(path.join(distDir, 'media', 'index.html'), 'utf-8');
    expect(mediaHtml).toContain(`${SITE_URL}/logo.png`);
    expect(mediaHtml).toContain(`${SITE_URL}/logo-dark.png`);
    expect(mediaHtml).toContain(`${SITE_URL}/logo-square.png`);
    expect(mediaHtml).toContain(`${SITE_URL}/badge.svg`);
    expect(mediaHtml).toContain(`${SITE_URL}/badge.png`);

    for (const shot of APP_SCREENSHOTS) {
      expect(mediaHtml).toContain(absoluteAssetUrl(shot.jpgPath));
      expect(mediaHtml).toContain(absoluteAssetUrl(shot.webpPath));
    }

    const sitemap = fs.readFileSync(path.join(distDir, 'sitemap-0.xml'), 'utf-8');
    expect(sitemap).toContain(`${SITE_URL}/media/`);
  });

  it('builds /media.json and /llms.txt with verifiable direct image file URLs', () => {
    const mediaJsonPath = path.join(distDir, 'media.json');
    expect(fs.existsSync(mediaJsonPath), 'dist/media.json must exist').toBe(true);
    const media = JSON.parse(fs.readFileSync(mediaJsonPath, 'utf-8'));

    expect(media.logo.primary).toBe(`${SITE_URL}/logo.png`);
    expect(media.logo.webp).toBe(`${SITE_URL}/logo.webp`);
    expect(media.logo.square).toBe(`${SITE_URL}/logo-square.png`);
    expect(media.screenshots).toHaveLength(APP_SCREENSHOTS.length);
    for (const shot of media.screenshots) {
      expect(shot.jpgUrl).toMatch(/^https:\/\/0xtsoa\.dev\/media\/screenshots\/.*\.jpg$/);
      expect(shot.webpUrl).toMatch(/^https:\/\/0xtsoa\.dev\/media\/screenshots\/.*\.webp$/);
    }

    const llmsTxt = fs.readFileSync(path.join(distDir, 'llms.txt'), 'utf-8');
    expect(llmsTxt).toContain(`${SITE_URL}/logo.png`);
    expect(llmsTxt).toContain(`${SITE_URL}/media/`);
    expect(llmsTxt).toContain(`${SITE_URL}/media.json`);
    expect(llmsTxt).toContain(`${SITE_URL}/media/screenshots/01-home-hero.jpg`);
  });
});
