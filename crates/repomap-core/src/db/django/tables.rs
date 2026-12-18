use super::*;

/// Tables for one concrete model: columns, keys, indexes and the join tables
/// its `ManyToManyField`s own.
pub(super) fn django_tables(schema: &mut DbSchema, ctx: &DjangoCtx, f: &DjangoFile, c: &DjangoClass) {
    let table = django_file_table(ctx, f, c);
    let source = format!("{}:{}", f.path, c.line);
    let mut t =
        Table { name: table.clone(), kind: "table".into(), source: source.clone(), aliases: vec![c.name.clone()], ..Default::default() };
    let fields = ctx.fields(c);
    let mut has_pk = false;
    for fl in &fields {
        if fl.many_to_many {
            continue;
        }
        if fl.primary_key {
            has_pk = true;
        }
        t.columns.push(Column {
            name: fl.column.clone(),
            data_type: fl.type_name.to_ascii_lowercase(),
            nullable: fl.nullable && !fl.primary_key,
            primary_key: fl.primary_key,
        });
        if let Some(target) = &fl.target {
            t.foreign_keys.push(ForeignKey {
                columns: vec![fl.column.clone()],
                ref_table: ctx.ref_table(&table, target),
                ref_columns: ctx.ref_columns(c, target, fl.to_field.as_deref()),
            });
        }
        if fl.unique {
            t.indexes.push(IndexDef { name: String::new(), columns: vec![fl.column.clone()], unique: true });
        } else if fl.db_index {
            t.indexes.push(IndexDef { name: String::new(), columns: vec![fl.column.clone()], unique: false });
        }
    }
    let parents = ctx.concrete_bases(c);
    if let Some(p) = parents.first() {
        // Multi-table inheritance: the child's primary key links to the parent.
        let col = format!("{}_ptr_id", p.name.to_lowercase());
        let ref_table = ctx.table_of_class(&p.name).unwrap_or(&p.name).to_string();
        t.columns.insert(0, Column { name: col.clone(), data_type: "onetoonefield".into(), nullable: false, primary_key: true });
        t.foreign_keys.push(ForeignKey { columns: vec![col], ref_table, ref_columns: vec![ctx.pk_column(p)] });
    } else if !has_pk {
        // Django adds an auto primary key unless a field declares one.
        t.columns.insert(0, Column { name: "id".into(), data_type: "bigautofield".into(), nullable: false, primary_key: true });
    }
    // `Meta.indexes` / `constraints`, `unique_together` and `index_together`,
    // as inherited through `class Meta(Base.Meta)`.
    let meta = ctx.meta_of(c);
    let app_label = meta.app_label.clone().unwrap_or_else(|| f.app.clone());
    let model_name = c.name.to_lowercase();
    for mut i in meta.indexes.unwrap_or_default().into_iter().chain(meta.constraints.unwrap_or_default()) {
        // Django fills `%(class)s` / `%(app_label)s` in per model, so one
        // abstract base can name each child's index.
        if i.name.contains('%') {
            i.name = i.name.replace("%(app_label)s", &app_label).replace("%(class)s", &model_name);
        }
        t.indexes.push(i);
    }
    for g in meta.unique_together.unwrap_or_default() {
        t.indexes.push(IndexDef { name: String::new(), columns: g.iter().map(|n| ctx.column_of(&fields, n)).collect(), unique: true });
    }
    for g in meta.index_together.unwrap_or_default() {
        t.indexes.push(IndexDef { name: String::new(), columns: g.iter().map(|n| ctx.column_of(&fields, n)).collect(), unique: false });
    }
    schema.upsert(t);
    // A plain ManyToManyField gets an implicit join table `<table>_<field>`
    // with a primary key, a foreign key per side and a unique pair.
    for fl in &fields {
        if !fl.many_to_many || fl.through.is_some() {
            continue;
        }
        let target = fl.target.clone().unwrap_or_default();
        let target_table = ctx.ref_table(&table, &target);
        let self_ref = target == "self" || target_table == table;
        let own_name = c.name.to_lowercase();
        let target_name = {
            let n = ctx.target_model_name(&target);
            if n.is_empty() {
                py_name(&target).to_lowercase()
            } else {
                n
            }
        };
        let (from_col, to_col) = if self_ref {
            (format!("from_{own_name}_id"), format!("to_{own_name}_id"))
        } else {
            (format!("{own_name}_id"), format!("{target_name}_id"))
        };
        let mut j = Table {
            name: fl.join_table.clone().unwrap_or_else(|| format!("{table}_{}", fl.name)),
            kind: "table".into(),
            source: source.clone(),
            ..Default::default()
        };
        j.columns = vec![
            Column { name: "id".into(), data_type: "bigautofield".into(), nullable: false, primary_key: true },
            Column { name: from_col.clone(), data_type: "foreignkey".into(), nullable: false, primary_key: false },
            Column { name: to_col.clone(), data_type: "foreignkey".into(), nullable: false, primary_key: false },
        ];
        j.foreign_keys = vec![
            ForeignKey { columns: vec![from_col.clone()], ref_table: table.clone(), ref_columns: vec![ctx.pk_column(c)] },
            ForeignKey { columns: vec![to_col.clone()], ref_table: target_table, ref_columns: ctx.ref_columns(c, &target, None) },
        ];
        j.indexes = vec![
            IndexDef { name: String::new(), columns: vec![from_col.clone(), to_col.clone()], unique: true },
            IndexDef { name: String::new(), columns: vec![from_col, to_col], unique: false },
        ];
        schema.upsert(j);
    }
}
