# Recipe: translate a course and check it fits

1. Export the strings:

   ```sh
   coursecraft-cli export-xliff course.json --target-language fr -o course.fr.xlf
   ```

2. Translate each `<target>` in the file. Keep the ids, placeholders and tags exactly as they are.
3. Apply the translation to a copy:

   ```sh
   coursecraft-cli import-xliff course.json course.fr.xlf -o course.fr.json
   ```

   Exit 1 means some units were skipped (source changed, placeholder mismatch, a chart text that is too long); the report names them. Fix those and import again.
4. Render every slide in the translation and look for text that no longer fits (translations are often longer):

   ```sh
   coursecraft-cli render course.fr.json --slide s-intro -o fr-s-intro.png
   ```

5. If a text box overflows, fix it with `object.set_autofit` (`"autofit": "shrink"`) or widen it with `object.update`, run the script, and render again.

## Keep the languages in one course

Add the language to the course first, then import into it: the main texts stay, and learners choose the language in the player.

```sh
coursecraft-cli import-xliff course.ccraft course.fr.xlf --language fr -o course2.ccraft
coursecraft-cli validate course2.ccraft
coursecraft-cli one-language course2.ccraft --language fr -o course.fr.ccraft
coursecraft-cli render course.fr.ccraft --slide s-intro -o fr-s-intro.png
```

Add a language with `language.add` (`{"language": "fr"}`) in a script. `language.report` lists what is not translated or out of date. `publish` writes one package with every language, `publish --each-language` one package each.

## Sample courses in other scripts

Three small safety courses show text in Arabic, Hindi and Japanese (each in the same format as `examples/hello-course`, with a `pass.inputs.json` that answers its question correctly):

- `examples/languages-arabic` — `language: ar`, right-to-left paragraphs with a bulleted list, a multiple-choice question with feedback.
- `examples/languages-hindi` — `language: hi`, Devanagari conjuncts and a numbered list.
- `examples/languages-japanese` — `language: ja`, a long paragraph that wraps with kinsoku punctuation rules and a text-entry question.

Try them with:

```sh
coursecraft-cli validate examples/languages-arabic/course.json
coursecraft-cli simulate examples/languages-arabic/course.json examples/languages-arabic/pass.inputs.json
coursecraft-cli render examples/languages-japanese/course.json --slide s-paragraph -o ja-paragraph.png
```

Note: on macOS, `validate` reports one font notice for the Hindi sample ("Kohinoor Devanagari is embedded whole to preserve text shaping") because Devanagari conjuncts need the font's shaping tables at publish; the course itself has no errors or other warnings.
