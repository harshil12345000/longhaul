// Opens the "Change icon" dialog for a project from anywhere (title bar, sidebar tree, palette):
//   import { changeProjectIcon } from "../../lib/shell/iconEditor.svelte"; changeProjectIcon(project.id);
class IconEditor {
  projectId = $state<string | null>(null);
}
export const iconEditor = new IconEditor();

export function changeProjectIcon(projectId: string): void {
  iconEditor.projectId = projectId;
}
