import type { APIRoute } from 'astro';
import { getCollection, type CollectionEntry } from 'astro:content';
import { canonicalConfigJson } from '../../../../lib/registry-api';

export async function getStaticPaths() {
  const configs = await getCollection('configs');
  return configs.map((entry) => {
    const [author, slug] = entry.id.split('/');
    return { params: { author, slug }, props: { entry } };
  });
}

export const GET: APIRoute = ({ props }) => {
  const { entry } = props as { entry: CollectionEntry<'configs'> };
  return new Response(canonicalConfigJson(entry.data), {
    status: 200,
    headers: { 'Content-Type': 'application/json; charset=utf-8' },
  });
};
