import { createContext, useContext } from 'react';

/** F-30 (v0.8.5): the SafeForm submit context, outside the component file (fast refresh). */
export const SubmitCtx = createContext<(() => void) | null>(null);
export const useFormSubmit = () => useContext(SubmitCtx);
