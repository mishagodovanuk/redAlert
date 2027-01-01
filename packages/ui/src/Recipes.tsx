import type { Recipe, RecipeRow } from "@osint/client";
import { Fragment, useMemo } from "react";
import * as act from "./app/actions";
import { get, useApp } from "./app/state";
import { useT } from "./app/text";
import { Icon } from "./parts/parts";
import { type Row, type Shelf, ShelfPage } from "./shelf";
import { Flaws, Languages, Num, Text, Types, useForm } from "./sources/form";
import { read, write } from "./sources/record";

const blankStep = (): Recipe["steps"][number] => ({ sources: [], types: [], most: 10 });

const row = ({ id, revision, recipe }: RecipeRow): Row<Recipe> => ({ id, revision, item: recipe });

const RECIPES: Shelf<Recipe> = {
  page: "recipes",
  list: "recipes",
  one: "recipe",
  words: {
    title: "nav.recipes", text: "recipes.text", none: "recipes.none", create: "recipes.create", new: "recipes.new", defaults: "recipes.defaults",
    back: "say.recipe_back", deleted: "say.recipe_deleted", saved: "say.recipe_saved", had_defaults: "say.default_recipes", no_defaults: "say.no_default_recipes",
    trash: "recipes.trash", purge: "recipes.purge", import: "recipes.import", export: "recipes.export"
  },
  rows: () => get().recipes.map(row),
  load: () => Promise.all([act.loadRecipes(), act.loadSources()]),
  add: (recipe) => act.call({ op: "recipe.add", args: { recipe } }),
  update: async ({ id, revision }, recipe) => row(await act.call({ op: "recipe.update", args: { id, base: revision, recipe } })),
  drop: (id, gone) => (gone ? act.call({ op: "recipe.delete", args: { id } }) : act.call({ op: "recipe.restore", args: { id } })),
  defaults: () => act.call({ op: "recipe.defaults" }),
  trash: async () => (await act.call({ op: "recipe.trash" })).map(row),
  purge: (id) => act.call({ op: "recipe.purge", args: { id } }),
  history: async (id) => (await act.call({ op: "recipe.history", args: { id } })).map(({ recipe, ...v }) => ({ ...v, item: recipe })),
  yaml: (recipe) => act.call({ op: "recipe.yaml", args: { recipe } }),
  parse: (text) => act.call({ op: "recipe.parse", args: { text } }),
  blank: () => ({ name: "", description: "", input: ["domain"], steps: [blankStep()] })
};

export function Recipes() {
  const t = useT();
  useApp((s) => s.recipes);
  const sources = useApp((s) => s.sources);
  const names = useMemo(() => new Map(sources.map((s) => [s.id, s.name])), [sources]);
  return (
    <ShelfPage of={RECIPES} columns={<><th>{t("recipes.input")}</th><th>{t("recipes.steps")}</th></>} cells={(r) => (
      <>
        <td>{r.input.map((x) => t.named("type", x)).join(", ")}</td>
        <td><ol>{r.steps.map((s, i) => <li key={i}>{s.sources.map((id, n) => <Fragment key={id}>{n ? ", " : null}{names.get(id) ?? (names.size ? <span className="tag warn">{t("recipes.no_source", { id })}</span> : id)}</Fragment>)}</li>)}</ol></td>
      </>
    )}>
      {(recipe, change) => <Fields recipe={recipe} setSteps={(steps) => change({ ...recipe, steps })} />}
    </ShelfPage>
  );
}

function Fields({ recipe, setSteps }: { recipe: Recipe; setSteps: (steps: Recipe["steps"]) => void }) {
  const t = useT();
  return (
    <>
      <Text at="name" label={t("edit.name")} />
      <Languages at="description" label={t("edit.description")} />
      <Types at="input" label={t("recipes.input")} hint={t("recipes.input_hint")} />
      {recipe.steps.map((_, i) => (
        // Steps have no id, so use the index.
        <section className="step" key={i} aria-labelledby={`step-${i}`}>
          <div className="row">
            <h2 className="grow" id={`step-${i}`}>{t("recipes.step", { number: i + 1 })}</h2>
            {recipe.steps.length > 1 ? <button type="button" className="quiet" aria-label={t("recipes.remove_step", { number: i + 1 })} title={t("recipes.remove_step", { number: i + 1 })} onClick={() => setSteps(recipe.steps.toSpliced(i, 1))}><Icon name="close" /></button> : null}
          </div>
          {i ? (
            <>
              <Types at={`steps[${i}].types`} label={t("recipes.types")} />
              <Num at={`steps[${i}].most`} label={t("recipes.most")} hint={t("recipes.most_hint")} max={50} />
            </>
          ) : null}
          <Sources at={`steps[${i}].sources`} types={i ? recipe.steps[i]?.types ?? [] : recipe.input} />
        </section>
      ))}
      <Flaws at="steps" />
      {recipe.steps.length < 4 ? <button type="button" className="btn" id="add-step" onClick={() => setSteps([...recipe.steps, blankStep()])}>{t("recipes.add_step")}</button> : null}
    </>
  );
}

/** Unavailable sources stay listed until the user removes them. */
function Sources({ at, types }: { at: string; types: string[] }) {
  const t = useT();
  const all = useApp((s) => s.sources);
  const { record, change } = useForm();
  const chosen = read(record, at) as string[];
  const put = (next: string[]) => change((r) => write(r, at, next));
  const fits = (s: (typeof all)[number]) => s.kind !== "link" && types.some((x) => s.inputs.includes(x));
  const others = all.filter((s) => fits(s) && !chosen.includes(s.id)).toSorted((a, b) => a.name.localeCompare(b.name));
  return (
    <fieldset className="rows" data-field={at}>
      <legend>{t("recipes.sources")}</legend>
      <small className="muted">{t("recipes.sources_hint")}</small>
      {chosen.map((id) => {
        const s = all.find((x) => x.id === id);
        const name = s?.name ?? t("recipes.no_source", { id });
        return (
          <div className="rw" key={id}>
            <span className="grow">{name}</span>
            {s && !fits(s) ? <span className="tag warn">{t("left_out.does_not_fit")}</span> : null}
            {s && !s.enabled ? <span className="tag">{t("left_out.off")}</span> : null}
            <button type="button" className="quiet" aria-label={t("edit.remove", { name })} title={t("edit.remove", { name })} onClick={() => put(chosen.filter((x) => x !== id))}><Icon name="close" /></button>
          </div>
        );
      })}
      <Flaws at={at} />
      <select name={at} aria-label={t("recipes.add_source")} value="" disabled={!others.length} onChange={(e) => { if (e.target.value) put([...chosen, e.target.value]); }}>
        <option value="">{t("recipes.add_source")}</option>
        {others.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
      </select>
    </fieldset>
  );
}
