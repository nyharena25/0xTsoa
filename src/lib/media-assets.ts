import { SITE_URL, withBase } from '../../site.config';

export interface BrandAsset {
  id: string;
  title: string;
  description: string;
  path: string;
  webpPath?: string;
  mimeType: 'image/png' | 'image/svg+xml' | 'image/webp';
  width: number;
  height: number;
  alt: string;
  darkSurface?: boolean;
}

export interface AppScreenshot {
  id: string;
  order: number;
  title: string;
  caption: string;
  alt: string;
  jpgPath: string;
  webpPath: string;
  width: number;
  height: number;
  pagePath: string;
  pageLabel: string;
  featuredOnHome?: boolean;
}

export const BRAND_ASSETS: readonly BrandAsset[] = [
  {
    id: 'logo-light',
    title: '0xTsoa Official Wordmark (Light)',
    description: 'Primary horizontal pixel-brick wordmark on a clean white canvas for press, directories, and light surfaces.',
    path: '/logo.png',
    webpPath: '/logo.webp',
    mimeType: 'image/png',
    width: 1200,
    height: 420,
    alt: '0xTsoa official horizontal pixel-brick wordmark logo on a white background',
  },
  {
    id: 'logo-dark',
    title: '0xTsoa Official Wordmark (Dark)',
    description: 'Inverted horizontal wordmark in paper white on slate ink (#0F172A) for dark surfaces and terminal themes.',
    path: '/logo-dark.png',
    webpPath: '/logo-dark.webp',
    mimeType: 'image/png',
    width: 1200,
    height: 420,
    alt: '0xTsoa official horizontal pixel-brick wordmark logo on a dark slate background',
    darkSurface: true,
  },
  {
    id: 'logo-square',
    title: '0xTsoa Square Brand Mark (512×512)',
    description: 'Square icon mark on warm paper (#FAF9F5) for app launchers, web manifests, avatars, and directory thumbnails.',
    path: '/logo-square.png',
    webpPath: '/logo-square.webp',
    mimeType: 'image/png',
    width: 512,
    height: 512,
    alt: '0xTsoa square 512x512 brand mark icon on warm paper background',
  },
  {
    id: 'logo-svg',
    title: '0xTsoa Vector Wordmark (SVG)',
    description: 'Scalable vector polygon geometry using currentColor so it adapts to any background.',
    path: '/logo-bd-brick.svg',
    mimeType: 'image/svg+xml',
    width: 1612,
    height: 307,
    alt: '0xTsoa scalable vector SVG wordmark logo',
  },
  {
    id: 'og-card',
    title: 'Open Graph Social Card (1200×630)',
    description: 'Default link preview card used across social platforms, search engines, and chat embeds.',
    path: '/og.png',
    mimeType: 'image/png',
    width: 1200,
    height: 630,
    alt: '0xTsoa Open Graph social preview card showing Reproducible Linux desktop configs and dotfiles',
  },
  {
    id: 'badge-svg',
    title: 'Indexed on 0xTsoa Badge (SVG)',
    description: 'Compact vector README badge for dotfile authors and curated lists linking back to 0xTsoa.',
    path: '/badge.svg',
    mimeType: 'image/svg+xml',
    width: 154,
    height: 20,
    alt: 'Indexed on 0xTsoa vector status badge',
  },
  {
    id: 'badge-png',
    title: 'Indexed on 0xTsoa Badge (PNG, 2×)',
    description: 'High-DPI raster PNG badge for platforms, wikis, or forums that do not render inline SVG.',
    path: '/badge.png',
    mimeType: 'image/png',
    width: 308,
    height: 40,
    alt: 'Indexed on 0xTsoa raster PNG status badge',
  },
] as const;

export const APP_SCREENSHOTS: readonly AppScreenshot[] = [
  {
    id: 'home-hero',
    order: 1,
    title: 'Homepage Hero & Brand Identity',
    caption: 'Landing page featuring the 0xTsoa pixel-brick wordmark, Wayland & X11 badge, quick terminal search bar, and Explore All / Manifesto CTAs.',
    alt: '0xTsoa homepage hero displaying the pixel-brick logo, headline Reproducible Linux desktop configs and dotfiles, and Explore All button',
    jpgPath: '/media/screenshots/01-home-hero.jpg',
    webpPath: '/media/screenshots/01-home-hero.webp',
    width: 1024,
    height: 575,
    pagePath: '/',
    pageLabel: 'Home',
    featuredOnHome: true,
  },
  {
    id: 'home-spotlight',
    order: 2,
    title: 'Interactive Top 5 Spotlight',
    caption: 'Recently updated desktop configs with widescreen preview, FastFetch system specs, one-line installer download command, and GitHub upvotes.',
    alt: '0xTsoa homepage Spotlight showcase displaying live setup preview, system specifications card, download installer command, and GitHub upvote button',
    jpgPath: '/media/screenshots/02-home-spotlight.jpg',
    webpPath: '/media/screenshots/02-home-spotlight.webp',
    width: 1024,
    height: 576,
    pagePath: '/#vitrine-spotlight',
    pageLabel: 'Home Spotlight',
    featuredOnHome: true,
  },
  {
    id: 'catalog',
    order: 3,
    title: 'Linux Dotfiles & Desktop Ricing Catalog',
    caption: 'Full filterable directory of 170+ Linux setups, themes, and tools with sidebar facets (desktop part, compositor, style, distro), search, favorites, and sorting.',
    alt: '0xTsoa Linux Dotfiles and Desktop Ricing Catalog showing sidebar category filters, search bar, sort controls, and configuration cards',
    jpgPath: '/media/screenshots/03-catalog.jpg',
    webpPath: '/media/screenshots/03-catalog.webp',
    width: 1024,
    height: 640,
    pagePath: '/catalogue/',
    pageLabel: 'Catalog',
    featuredOnHome: true,
  },
  {
    id: 'config-overview',
    order: 4,
    title: 'Configuration Spec & At a Glance Summary',
    caption: 'Every entry highlights install difficulty, changed paths, rollback instructions, upstream maintenance, exact pinned Git commit, and compatible desktops.',
    alt: '0xTsoa configuration detail page for Illogical Impulse Dots showing At a Glance cards for difficulty, impact, undo, maintenance, pinned version, and overview',
    jpgPath: '/media/screenshots/04-config-overview.jpg',
    webpPath: '/media/screenshots/04-config-overview.webp',
    width: 1024,
    height: 640,
    pagePath: '/configs/end-4/dots-hyprland/',
    pageLabel: 'Config Overview',
    featuredOnHome: true,
  },
  {
    id: 'config-install',
    order: 5,
    title: 'Safe Installation, Integrity & Rollback',
    caption: 'Guided installer with --dry-run preview, GitHub build attestation verification, automatic backups, --rollback recovery, and manual git commands.',
    alt: '0xTsoa Installation and Deployment section with Before you install safety notice, origin, integrity, impact, recovery cards, and manual git commands',
    jpgPath: '/media/screenshots/05-config-install.jpg',
    webpPath: '/media/screenshots/05-config-install.webp',
    width: 1024,
    height: 640,
    pagePath: '/configs/end-4/dots-hyprland/#installation',
    pageLabel: 'Safe Installer',
    featuredOnHome: true,
  },
  {
    id: 'config-gallery',
    order: 6,
    title: 'Configuration Screenshot Gallery',
    caption: 'Curated multi-image desktop preview grid with fullscreen modal lightbox and keyboard navigation.',
    alt: '0xTsoa Screenshot Gallery grid showing 12 numbered desktop capture thumbnails and a Fullscreen viewer button',
    jpgPath: '/media/screenshots/06-config-gallery.jpg',
    webpPath: '/media/screenshots/06-config-gallery.webp',
    width: 1024,
    height: 640,
    pagePath: '/configs/end-4/dots-hyprland/#screenshots',
    pageLabel: 'Screenshot Gallery',
  },
  {
    id: 'config-readme',
    order: 7,
    title: 'Sanitized Pinned README Preview',
    caption: 'Upstream repository documentation fetched at the exact pinned commit SHA, sanitized to HTML, with links back to the source forge.',
    alt: '0xTsoa Documentation and Guide panel rendering a sanitized excerpt of the upstream GitHub README with raw and source links',
    jpgPath: '/media/screenshots/07-config-readme.jpg',
    webpPath: '/media/screenshots/07-config-readme.webp',
    width: 1024,
    height: 640,
    pagePath: '/configs/end-4/dots-hyprland/#readme',
    pageLabel: 'README Excerpt',
  },
  {
    id: 'config-keybindings',
    order: 8,
    title: 'Keyboard Shortcuts & Related Setups',
    caption: 'Structured hotkey reference table (keys, action, effect) paired with related setups sharing the same window manager and ecosystem.',
    alt: '0xTsoa Keyboard Shortcuts reference table and Related Setups cards on a configuration detail page',
    jpgPath: '/media/screenshots/08-config-keybindings.jpg',
    webpPath: '/media/screenshots/08-config-keybindings.webp',
    width: 1024,
    height: 640,
    pagePath: '/configs/end-4/dots-hyprland/#keybindings',
    pageLabel: 'Keybindings & Related',
  },
  {
    id: 'config-author-badge',
    order: 9,
    title: 'Author Verification & README Badge',
    caption: 'Repository owners can claim entries via GitHub ownership check, request edits/removal, and copy the Indexed on 0xTsoa badge.',
    alt: '0xTsoa For the Author panel featuring the Indexed on 0xTsoa badge markdown snippet, Claim this entry button, and Submit your setup callout',
    jpgPath: '/media/screenshots/09-config-author-badge.jpg',
    webpPath: '/media/screenshots/09-config-author-badge.webp',
    width: 1024,
    height: 640,
    pagePath: '/configs/end-4/dots-hyprland/#author',
    pageLabel: 'Author & Badges',
  },
  {
    id: 'docs-guides',
    order: 10,
    title: 'Linux Desktop Customization Guides & Docs',
    caption: 'Beginner guides on ricing, safe dotfile rollbacks, and GTK/Qt theme matching, plus topic hubs comparing Hyprland, GNOME, KDE Plasma, and AwesomeWM.',
    alt: '0xTsoa Docs page listing Start Here beginner guides and Desktops and Full Setups topic hub cards for Dotfiles, Hyprland, GNOME, KDE Plasma, and AwesomeWM',
    jpgPath: '/media/screenshots/10-docs-guides.jpg',
    webpPath: '/media/screenshots/10-docs-guides.webp',
    width: 1024,
    height: 640,
    pagePath: '/docs/',
    pageLabel: 'Docs & Guides',
    featuredOnHome: true,
  },
  {
    id: 'contribute',
    order: 11,
    title: 'Zero-Database Contribution Pipeline (CLI, PR & Issue Form)',
    caption: 'Submit configurations via Method 0 instant zerotsoa CLI publishing (zerotsoa publish), Method 1 Direct Pull Request against configs/<author>/<slug>.json, or Method 2 GitHub Issue Form.',
    alt: '0xTsoa Contribute page presenting Method 0 instant publish via zerotsoa CLI above Method 1 Direct Pull Request and Method 2 GitHub Issue Form',
    jpgPath: '/media/screenshots/11-contribute.jpg',
    webpPath: '/media/screenshots/11-contribute.webp',
    width: 1024,
    height: 640,
    pagePath: '/contribute/',
    pageLabel: 'Contribute',
  },
  {
    id: 'ci-security-rules',
    order: 12,
    title: 'CI Validation & Install-Step Security Rules',
    caption: 'Automated checks enforce SHA-256 script digests, allowlisted screenshot hosts, pinned source commits, and safe non-destructive install steps.',
    alt: '0xTsoa CI Validation and Security Rules checklist detailing script SHA-256 hashes, allowed screenshot hosts, pinned source refs, and install-step standards',
    jpgPath: '/media/screenshots/12-ci-security-rules.jpg',
    webpPath: '/media/screenshots/12-ci-security-rules.webp',
    width: 1024,
    height: 640,
    pagePath: '/contribute/',
    pageLabel: 'CI Security Rules',
  },
  {
    id: 'zerotsoa-cli-tui',
    order: 13,
    title: 'ZeroTsoa Pure-Rust CLI & Guided TUI (Beta)',
    caption: 'Interactive 3-step terminal interface (Discover & Filter, Inspect & Compatibility, Safe Install) with live OS/compositor detection, offline local fallback, and atomic BLAKE3 rollback.',
    alt: 'zerotsoa pure-Rust Guided TUI displaying the 0xTsoa pixel-brick banner, detected OS and package manager, live search filter, and compatible Linux desktop configurations table',
    jpgPath: '/media/screenshots/13-zerotsoa-cli-tui.jpg',
    webpPath: '/media/screenshots/13-zerotsoa-cli-tui.webp',
    width: 1024,
    height: 597,
    pagePath: '/docs/zerotsoa-cli/',
    pageLabel: 'CLI & TUI',
    featuredOnHome: true,
  },
] as const;

export const HOME_SHOWCASE_SCREENSHOTS = APP_SCREENSHOTS.filter((s) => s.featuredOnHome);

/** Builds the canonical absolute URL on SITE_URL (or custom origin) for a public asset path. */
export function absoluteAssetUrl(assetPath: string, origin: string = SITE_URL): string {
  return new URL(withBase(assetPath), origin).href;
}

/** Builds a Schema.org ImageObject node for a brand asset. */
export function brandAssetImageObject(asset: BrandAsset, origin: string = SITE_URL): Record<string, unknown> {
  const url = absoluteAssetUrl(asset.path, origin);
  return {
    '@type': 'ImageObject',
    '@id': `${url}#image`,
    url,
    contentUrl: url,
    name: asset.title,
    caption: asset.alt,
    encodingFormat: asset.mimeType,
    width: asset.width,
    height: asset.height,
  };
}

/** Builds a Schema.org ImageObject node for an app screenshot (direct .jpg URL). */
export function screenshotImageObject(shot: AppScreenshot, origin: string = SITE_URL): Record<string, unknown> {
  const url = absoluteAssetUrl(shot.jpgPath, origin);
  return {
    '@type': 'ImageObject',
    '@id': `${url}#image`,
    url,
    contentUrl: url,
    name: shot.title,
    caption: shot.alt,
    description: shot.caption,
    encodingFormat: 'image/jpeg',
    width: shot.width,
    height: shot.height,
  };
}
