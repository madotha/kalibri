import { describe, expect, it, vi } from 'vitest';
import { ApiError } from './api/client.ts';
import { stepUp, withStepUp } from './step-up.svelte.ts';

const needed = () => new ApiError({ kind: 'step_up_required' });

describe('withStepUp', () => {
	it('runs the action once when no step-up is needed', async () => {
		const action = vi.fn().mockResolvedValue('done');
		await expect(withStepUp(action)).resolves.toBe('done');
		expect(action).toHaveBeenCalledTimes(1);
		expect(stepUp.pending).toBeNull();
	});

	it('asks, then runs the action again after the step-up', async () => {
		const action = vi.fn().mockRejectedValueOnce(needed()).mockResolvedValueOnce('done');
		const result = withStepUp(action);
		await vi.waitFor(() => expect(stepUp.pending).not.toBeNull());
		stepUp.pending?.done(true);
		await expect(result).resolves.toBe('done');
		expect(action).toHaveBeenCalledTimes(2);
		expect(stepUp.pending).toBeNull();
	});

	it('gives up with the original failure when the dialog is cancelled', async () => {
		const first = needed();
		const action = vi.fn().mockRejectedValueOnce(first);
		const result = withStepUp(action);
		await vi.waitFor(() => expect(stepUp.pending).not.toBeNull());
		stepUp.pending?.done(false);
		await expect(result).rejects.toBe(first);
		expect(action).toHaveBeenCalledTimes(1);
	});

	it('passes other failures through without asking', async () => {
		const other = new ApiError({ kind: 'network' });
		await expect(withStepUp(() => Promise.reject(other))).rejects.toBe(other);
		expect(stepUp.pending).toBeNull();
	});
});
