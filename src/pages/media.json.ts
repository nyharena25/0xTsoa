import type { APIRoute } from 'astro';
import { SITE_URL, REPO_URL, withBase } from '../../site.config';
import { BRAND_ASSETS, APP_SCREENSHOTS, absoluteAssetUrl } from '../lib/media-assets';

export const GET: APIRoute = async () => {
  const payload = {
    name: '0xTsoa',
    alternateName: ['ZeroTsoa', '0x Tsoa', '0xtsoa'],
    url: `${SITE_URL}${withBase('/')}`,
    mediaPage: `${SITE_URL}${withBase('/media/')}`,
    repository: REPO_URL,
    description:
      'Direct, stable image file URLs (.png, .jpg, .webp, .svg) for the official 0xTsoa brand logo, badges, social card, and rendered web application screenshots.',
    logo: {
      primary: absoluteAssetUrl('/logo.png'),
      webp: absoluteAssetUrl('/logo.webp'),
      dark: absoluteAssetUrl('/logo-dark.png'),
      darkWebp: absoluteAssetUrl('/logo-dark.webp'),
      square: absoluteAssetUrl('/logo-square.png'),
      squareWebp: absoluteAssetUrl('/logo-square.webp'),
      svg: absoluteAssetUrl('/logo-bd-brick.svg'),
    },
    socialCard: absoluteAssetUrl('/og.png'),
    badges: {
      svg: absoluteAssetUrl('/badge.svg'),
      png: absoluteAssetUrl('/badge.png'),
    },
    brandAssets: BRAND_ASSETS.map((asset) => ({
      id: asset.id,
      title: asset.title,
      description: asset.description,
      alt: asset.alt,
      url: absoluteAssetUrl(asset.path),
      ...(asset.webpPath ? { webpUrl: absoluteAssetUrl(asset.webpPath) } : {}),
      mimeType: asset.mimeType,
      width: asset.width,
      height: asset.height,
    })),
    screenshots: APP_SCREENSHOTS.map((shot) => ({
      id: shot.id,
      order: shot.order,
      title: shot.title,
      caption: shot.caption,
      alt: shot.alt,
      url: absoluteAssetUrl(shot.jpgPath),
      jpgUrl: absoluteAssetUrl(shot.jpgPath),
      webpUrl: absoluteAssetUrl(shot.webpPath),
      width: shot.width,
      height: shot.height,
      pageUrl: absoluteAssetUrl(shot.pagePath),
    })),
  };

  return new Response(JSON.stringify(payload, null, 2), {
    status: 200,
    headers: {
      'Content-Type': 'application/json; charset=utf-8',
    },
  });
};
