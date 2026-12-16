// Chord's real pages, routes and layout, opened at one route without a Tauri window.
import { createMemoryHistory, createRouter, RouterProvider } from '@chord/com.npmjs.tanstack__react-router';
import { useState } from 'react';
import { routeTree } from '../src/routeTree.gen.ts';

export function AppAt({ path }: { path: string }) {
	const [router] = useState(() => createRouter({
		routeTree,
		history: createMemoryHistory({ initialEntries: [path] }),
	}));
	return <RouterProvider router={router} />;
}
