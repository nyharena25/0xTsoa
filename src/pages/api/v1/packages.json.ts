import type { APIRoute } from 'astro';
import { loadPackagesJson } from '../../../lib/registry-api';

export const GET: APIRoute = () => {
  return new Response(loadPackagesJson(), {
    status: 200,
    headers: { 'Content-Type': 'application/json; charset=utf-8' },
  });
};
