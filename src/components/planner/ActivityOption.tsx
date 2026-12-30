import { TriangleAlert } from "lucide-react";
import { Switch, Tooltip } from "@/components/ui/primitives";
import { useLibraryActions, useScheduleEditor } from "@/lib/data";
import type { LibraryCourse } from "@/lib/types";

/** Choose the groups of a course activity by activity. The SIA page does not say whether a course
 * accepts different groups, so the warning stays visible while the option is on. */
export function ActivityOption({ item }: { item: LibraryCourse }) {
  const editor = useScheduleEditor();
  const actions = useLibraryActions();
  const { code } = item.course;

  const onChange = (byActivity: boolean) => {
    void actions.setByActivity(code, byActivity);
    if (!byActivity) editor.regroup(code, () => void actions.setByActivity(code, true));
  };

  return (
    <div className="px-3 pb-2 pt-1">
      <label className="flex cursor-pointer items-center gap-2 text-[12.5px]">
        <span className="flex flex-1 items-center gap-1.5">
          Elegir actividades por separado
          <Tooltip content="No sabemos si esta asignatura te deja inscribir grupos distintos o solo uno. Usa esta opción con cuidado.">
            <TriangleAlert className="size-3.5 shrink-0 text-warning" aria-label="Usa esta opción con cuidado" />
          </Tooltip>
        </span>
        <Switch checked={item.byActivity} onCheckedChange={onChange} />
      </label>
      {item.byActivity && (
        <p className="mt-1.5 rounded-lg bg-warning/10 px-2.5 py-1.5 text-xs text-warning">
          No sabemos si puedes inscribir grupos distintos en cada actividad o si todas deben ser del mismo. Confírmalo antes de inscribir.
        </p>
      )}
    </div>
  );
}
