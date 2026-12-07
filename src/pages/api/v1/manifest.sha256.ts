import type { APIRoute } from 'astro';
import { getCollection } from 'astro:content';
import { buildManifestSha256 } from '../../../lib/registry-api';

export const GET: APIRoute = async () => {
  const configs = await getCollection('configs');
  return new Response(buildManifestSha256(configs), {
    status: 200,
    headers: { 'Content-Type': 'text/plain; charset=utf-8' },
  });
};
