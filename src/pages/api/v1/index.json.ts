import type { APIRoute } from 'astro';
import { getCollection } from 'astro:content';
import { serializeApiV1Index } from '../../../lib/registry-api';

export const GET: APIRoute = async () => {
  const configs = await getCollection('configs');
  return new Response(serializeApiV1Index(configs), {
    status: 200,
    headers: { 'Content-Type': 'application/json; charset=utf-8' },
  });
};
