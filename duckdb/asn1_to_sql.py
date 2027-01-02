import math

import asn1tools
import json
import jinja2
import re


def get_members(asn1_module, asn1_type_name):
	asn1_type = asn1_module['types'][asn1_type_name]
	if 'members' in asn1_type:
		return asn1_type['members']
	else:
		return []

# returns NONE if the type is not found,
# otherwise returns (restrictions, sqlvalue)
def convert_asn1_default_to_sql_default(input_type):

	type_kind = input_type['type']
	
	if(type_kind == 'INTEGER'):
		sqltype = None
		
		# decide the SQL type based on the ASN.1 INTEGER constraints
		constraints = input_type.get('restricted-to', None)
		if not constraints:
			# exit with error if there are no constraints for INTEGER type
			raise ValueError(f"Type '{input_type}' is of type INTEGER but has no constraints defined.")

		# determine the number of bits needed to represent the range using log2
		min_value, max_value = constraints[0]
		range_size = max_value - min_value + 1
		bits_needed = math.ceil(math.log2(range_size))

		# determine the appropriate SQL type based on the number of bits needed
		if bits_needed <= 8:
			sql_type = "TINYINT"
		elif bits_needed <= 16:
			sql_type = "SMALLINT"
		elif bits_needed <= 32:
			sql_type = "INTEGER"
		elif bits_needed <= 64:
			sql_type = "BIGINT"
		elif bits_needed <= 128:
			sql_type = "HUGEINT"
		else:
			# use variable length type for larger ranges but emit warning
			sql_type = "BIGNUM"
			print(f"Warning: Range for INTEGER type exceeds 128 bits. Using {sql_type} as fallback.")

		#determine if the INTEGER type is signed or unsigned based on the minimum value
		if min_value >= 0:
			# there is no UBIGINT
			if sql_type != "BIGNUM":
				sql_type = "U" + sql_type  # prepend 'U' for unsigned types

		return [f"{{column}} BETWEEN {min_value} AND {max_value}"], sql_type
		
	elif(type_kind == 'GeneralString'):
		sqltype = "VARCHAR"
		restrictions = []
		if 'size' in input_type:
			size = input_type['size'][0]
			restrictions.append(f"LENGTH({{column}}) <= {size}")
			sqltype += f"({size})" # is completely optional in duckdb, but we can add it for clarity
		
		return restrictions, sqltype

	elif(type_kind == 'OCTET STRING'):
		# check if there is a size constraint
		if 'size' in input_type:
			size = input_type['size'][0]
			sqltype = f"UTINYINT[{size}]"
			restrictions = [] # no reason to have restrictions, since the size is already enforced by the type
			return restrictions, sqltype

	elif(type_kind == 'NumericString'):
		sqltype = "VARCHAR"
		restrictions = []
		if 'size' in input_type:
			if len(input_type['size'][0]) == 2:
				min_size, max_size = input_type['size'][0]
				restrictions.append(f"LENGTH({{column}}) BETWEEN {min_size} AND {max_size}")
				sqltype += f"({max_size})" # is completely optional in duckdb, but we can add it for clarity

		restrictions.append(f"{{column}} ~ '^[0-9 ]*$'") # only digits and spaces allowed
		return restrictions, sqltype
		
	else:
		return None, None


def create_schema(asn1_module, asn1_type_name, create_new_table = True, table_name = None, belongs_to_table = None, references = None):
	# check if the type is already defined in the schema. mark as visited if not
	# if asn1_type_name in asn1_module['types'] and 'asn1_to_sql_visited' not in asn1_module['types'][asn1_type_name]:
	# 	asn1_module['types'][asn1_type_name]['asn1_to_sql_visited'] = True
	# 	return {
	# 		'types': [],
	# 		'tables': []
	# 	}
	
	if asn1_type_name in asn1_module['types'] and 'asn1_to_sql_visited' in asn1_module['types'][asn1_type_name]:
		return {
			'types': [],
			'tables': []
		}
	asn1_module['types'][asn1_type_name]['asn1_to_sql_visited'] = True


	am_i_creating_a_table_in_this_call = create_new_table

	my_table_name = None
	schema = {
		'types': [],
		'tables': []
	} #list of sql statements

	# tables need to be created breadth first
	if am_i_creating_a_table_in_this_call:
		if table_name is not None:
			my_table_name = table_name
		else:
			my_table_name = asn1_type_name[0].lower() + asn1_type_name[1:]
		belongs_to_table = table_name
		schema['tables'].append({
			'name': my_table_name,
			'references': references,
		})

	restrictions, sqltype = None, None
	
	if asn1_type_name == 'DataHoraJE':
		sqltype = "TIMESTAMP_S"

	else:
		restrictions, sqltype = convert_asn1_default_to_sql_default(asn1_module['types'][asn1_type_name])
	
	if sqltype is not None:
		if restrictions is None or len(restrictions) == 0:
			schema['types'].append({
				'name': asn1_type_name,
				'sqltype': sqltype
			})
		else:
			schema['types'].append({
				'name': asn1_type_name,
				'sqltype': sqltype,
				'restrictions': {
					'kind': 'leaf',
					'checks': restrictions
				}
			})


		return schema

	if 'ENUMERATED' == asn1_module['types'][asn1_type_name]['type']:
		schema['types'].append({
			'name': asn1_type_name,
			'sqltype': 'ENUM',
			'values': [value[0] for value in asn1_module['types'][asn1_type_name]['values']]
		})
		# special case for origemVotosSA: may be NULL but is used as part of PK
		# add another option for not applied
		if asn1_type_name in ['OrigemVotosSA', 'TipoCedulaSA']:
			schema['types'][-1]['values'].append('N/A')
		return schema

	asn1_type_members = get_members(asn1_module, asn1_type_name)
	if asn1_type_members == []:
		raise ValueError(f"Type {asn1_type_name} has no members, cannot create table.")

	# am I creating a table for a choice? 
	if asn1_module['types'][asn1_type_name]['type'] == 'CHOICE' and am_i_creating_a_table_in_this_call:
		
		my_member_candidates = []
		how_many_choices = len(asn1_type_members)

		for member in asn1_type_members:
			member_type = member['type']
			member_name = member['name']
			if member_type == 'SEQUENCE OF':
				for submember in get_members(asn1_module, member['element']['type']):
					# check if I alredy have a candidate with this name
					if not any(candidate['asn1_def']['name'] == submember['name'] for candidate in my_member_candidates):
						my_member_candidates.append({
							'asn1_def': submember,
							'appears_in': [member_name],
						})
					else:
						# increment the count of the candidate with this name
						for candidate in my_member_candidates:
							if candidate['asn1_def']['name'] == submember['name']:
								candidate['appears_in'].append(member_name)

		my_members = []
		for candidate in my_member_candidates:

			member_schema = None
			if candidate['asn1_def']['type'] in asn1_module['types']:
				member_schema = create_schema(asn1_module, candidate['asn1_def']['type'], create_new_table = False, belongs_to_table = my_table_name)
				
				my_members.append({
					'name': candidate['asn1_def']['name'],
					'sqltype': candidate['asn1_def']['type'],
					'nullable': (len(candidate['appears_in']) < how_many_choices)

				})

			elif candidate['asn1_def']['type'] == 'SEQUENCE OF':
				sequence_of_type = candidate['asn1_def']['element']['type']
				if sequence_of_type in asn1_module['types']:
					# will become new table
					member_schema = create_schema(asn1_module, sequence_of_type, create_new_table = True, table_name = candidate['asn1_def']['name'], references = belongs_to_table)

			if member_schema:
				schema['types'].extend(member_schema['types'])
				schema['tables'].extend(member_schema['tables'])

		# add my members to my table
		next_table = next((table for table in schema['tables'] if table['name'] == my_table_name), None)
		if next_table is not None:
			next_table['columns'] = my_members

		return schema

	my_processed_members = []
	# restrictions for the members of this type, to be propagated to the parent type if any
	# restriction_dict_per_member = {}
	# who may have members? sequence, or choice in this case.
	for member in asn1_type_members:
		member_type = member['type']

		# special rule: if my member is CHOICE and one of its members is a SEQUENCE OF, then I must avoid
		# the creation of his members.
		# to do that, we will create a table for my member
		if member_type in asn1_module['types'] and asn1_module['types'][member_type]['type'] == 'CHOICE':
			if any(submember['type'] == 'SEQUENCE OF' for submember in get_members(asn1_module, member_type)):
				member_schema = create_schema(asn1_module, member_type, create_new_table = True, table_name = member['name'], references = belongs_to_table)
				schema['types'].extend(member_schema['types'])
				schema['tables'].extend(member_schema['tables'])

				continue

		if member_type == 'SEQUENCE OF':
			sequence_of_type = member['element']['type']
			
			if sequence_of_type in asn1_module['types']:
				# will become new table
				member_schema = create_schema(asn1_module, sequence_of_type, create_new_table = True, table_name = member['name'], references = belongs_to_table)
				schema['types'].extend(member_schema['types'])
				schema['tables'].extend(member_schema['tables'])

			else:
				# convert the sequence_of_type to SQL type if possible
				restrictions, sqltype = convert_asn1_default_to_sql_default(member['element'])
				
				if sqltype is None:
					raise ValueError(f"Member {member['name']} of type {member_type} has element type {sequence_of_type} which is not defined in the ASN.1 module, but can be converted to SQL type {sqltype}.")

				# create table for the sequence of primitive type
				schema['tables'].append({
					'name': member['name'],
					'columns': [{
						'name': member['name'],
						'sqltype': sqltype
					}],
					'references': belongs_to_table

				})

				if restrictions is not None and len(restrictions) > 0:
					schema['tables'][-1]['restrictions'] = {
						'kind': 'table',
						'fields': {
							member['name']: restrictions
						}
					}

		elif member_type in asn1_module['types']:
			# remember this table
			member_schema = create_schema(asn1_module, member_type, create_new_table = False, belongs_to_table = my_table_name)
			schema['types'].extend(member_schema['types'])
			schema['tables'].extend(member_schema['tables'])
			# I used this member!
			my_processed_members.append({
				'name': member['name'],
				'sqltype': member_type,
				'nullable': member.get('optional', False)
			})

		else:
			restrictions, sqltype = convert_asn1_default_to_sql_default(member)
			if sqltype is None:
				raise ValueError(f"Member {member['name']} of type {member_type} is not defined in the ASN.1 module, and cannot be converted to SQL type.")
			
			my_processed_members.append({
				'name': member['name'],
				'sqltype': sqltype
			})
			
	# return myself to the parent, processed
	if not am_i_creating_a_table_in_this_call:
		my_sql_type = None

		# should I be a UNION type or STRUCT?
		if asn1_module['types'][asn1_type_name]['type'] == 'CHOICE':
			my_sql_type = 'UNION'
			schema['types'].append({
				'name': asn1_type_name,
				'sqltype': my_sql_type,
				'members': my_processed_members
			})

		elif asn1_module['types'][asn1_type_name]['type'] == 'SEQUENCE':
			my_sql_type = 'STRUCT'
			schema['types'].append({
				'name': asn1_type_name,
				'sqltype': my_sql_type,
				'members': my_processed_members
			})
		else:
			raise ValueError(f"Type {asn1_type_name} is neither CHOICE nor SEQUENCE...")
		
		return schema

	else:
		# find which table I am creating and add the members to it as columns
		next_table = next((table for table in schema['tables'] if table['name'] == my_table_name), None)
		if next_table is not None:
			next_table['columns'] = my_processed_members
		return schema

leaf_types = [
	'VARCHAR',
	r'UTINYINT[\[\d+\]]',
	'BIGNUM',
	'HUGEINT',
	'BIGINT',
	'INTEGER',
	'SMALLINT',
	'TINYINT',
	'UHUGEINT',
	'UBIGINT',
	'UINTEGER',
	'USMALLINT',
	'UTINYINT',
	'ENUM'
]

# returns [{'field_name': ..., 'field_type': ...}, ...]
def flatten_field(schema, field_name, field_type): 
	# find in schema
	type_def = next((t for t in schema['types'] if t['name'] == field_type), None)
	
	if type_def is None: # reached a leaf type
		return [{
			'name': field_name,
			'sqltype': field_type
		}]

	elif type_def['sqltype'] == 'STRUCT':
		flattened_fields = []
		for member in type_def['members']:
			member_name = member['name']
			member_type = member['sqltype']
			flattened_fields.extend(flatten_field(schema, field_name + "_" + member_name, member_type))
		return flattened_fields
	elif type_def['sqltype'] == 'UNION':
		raise ValueError(f"Cannot flatten field {field_name} of type {field_type} because it is a UNION type. Consider redesigning your schema to avoid UNION types in primary keys or foreign keys.")

	
	elif re.fullmatch(r'|'.join(leaf_types), type_def['sqltype']):
		return [{
			'name': field_name,
			'sqltype': field_type
		}]


def solve_references(schema):
	# add foreign keys to tables that reference other tables
	for t in schema['tables']:
		
		# flatten primary keys if any
		if 'primary_key' in t and t['primary_key'] is not None:
			flattened_pk = []
			for pk_column_name in t['primary_key']:
				pk_column = next((col for col in t['columns'] if col['name'] == pk_column_name), None)
				pk_type = pk_column['sqltype'] if pk_column is not None else None
				if pk_type is None:
					raise ValueError(f"Table {t['name']} has a primary key {pk_column_name} which is not defined in its columns (or is defined as type None).")
				
				flattened_columns = flatten_field(schema, pk_column_name, pk_type)
				for column in flattened_columns:
					for attribute in ('nullable', 'default'):
						if attribute in pk_column:
							column[attribute] = pk_column[attribute]
				flattened_pk.extend(flattened_columns)

			# remove the original primary key columns from the table's columns
			t['columns'] = [col for col in t['columns'] if col['name'] not in t['primary_key']]
			# add the flattened primary key columns to the table's columns
			t['columns'] = flattened_pk + t['columns']
			# substitute the flattened primary key column names in the table's primary key
			t['primary_key'] = [col['name'] for col in flattened_pk]
			# if generating table for entidadeResultadoRDV, remove "local" from PK
			# it does not seem to be necessary as it is not even used in file names
			if t['name'] == 'entidadeResultadoRDV':
				t['primary_key'] = [col for col in t['primary_key'] if col != 'rdv_identificacao_local']
		

		if 'references' in t and t['references'] is not None:
			referenced_table = next((table for table in schema['tables'] if table['name'] == t['references']), None)
			
			if referenced_table is None:
				raise ValueError(f"Table {t['name']} references table {t['references']} which does not exist.")

			if 'primary_key' not in referenced_table or len(referenced_table['primary_key']) == 0:
				raise ValueError(f"Referenced table {referenced_table['name']} does not have a primary key defined.")

			referenced_table_pk = referenced_table['primary_key']
			referenced_table_name = referenced_table['name']

			t['foreign_keys'] = {
				'references_table': referenced_table_name,
				'columns': []
			}

			i_have_pk = len(t.get('primary_key', [])) > 0

			# add foreign key fields to the current table
			for pk_column_name, i in zip(referenced_table_pk, range(len(referenced_table_pk))):
				column_name_in_current_table = pk_column_name
				sqltype_in_current_table = next((col['sqltype'] for col in referenced_table['columns'] if col['name'] == pk_column_name), None)

				if sqltype_in_current_table is None:
					raise ValueError(f"Referenced table {referenced_table_name} does not have a column named {pk_column_name} which is part of its primary key.")
				
				t['columns'].insert(i, {
					'name': column_name_in_current_table,
					'sqltype': sqltype_in_current_table
				})
				t['foreign_keys']['columns'].append({
					'name_in_current_table': column_name_in_current_table,
					'name_in_referenced_table': pk_column_name
				})
				if i_have_pk:
					t['primary_key'].insert(i, column_name_in_current_table)

def solve_restrictions(schema):
	restrictions_dict = {}

	for t in schema['types']:
		if 'restrictions' in t and t['restrictions'] is not None and t['restrictions']['checks'] is not None and len(t['restrictions']['checks']) > 0:
			# garanteed to be a leaf. just add the checks to the restrictions_dict
			restrictions_dict[t['name']] = t['restrictions']
			# remove restriction from type, since it will be propagated to the tables
			del t['restrictions']

			continue

		# restrictions have not yet been solved for this type. branch out for struct and union types
		elif t['sqltype'] == 'STRUCT':

			for member in t['members']:
				if member['sqltype'] in restrictions_dict:
					if t['name'] not in restrictions_dict:		
						restrictions_dict[t['name']] = {
							'kind': 'struct',
							'fields': {},
						}

					restrictions_dict[t['name']]['fields'][member['name']] = restrictions_dict[member['sqltype']]
					restrictions_dict[t['name']]['fields'][member['name']]['nullable'] = member.get('nullable', False)
		
		elif t['sqltype'] == 'UNION':
			for member in t['members']:
				if member['sqltype'] in restrictions_dict:
					if t['name'] not in restrictions_dict:		
						restrictions_dict[t['name']] = {
							'kind': 'union',
							'variants': {},
						}

					restrictions_dict[t['name']]['variants'][member['name']] = restrictions_dict[member['sqltype']]

	# with open('restrictions.json', 'w') as fp:
	# 	json.dump(restrictions_dict, fp, indent = 2)

	for t in schema['tables']:
		for column in t['columns']:
			if column['sqltype'] in restrictions_dict:
				if t.get('restrictions', None) is None:
					t['restrictions'] = {
						'kind': 'table',
						'fields': {},
					}
				t['restrictions']['fields'][column['name']] = restrictions_dict[column['sqltype']]
				

def asn1_to_sql(asn1_file, sql_file, jinja_template):

	asn1_definitions = asn1tools.parse_files(asn1_file)

	module_name = list(asn1_definitions.keys())[0]
	print(f"Module name: {module_name}")

	module_dict = asn1_definitions[module_name]

	# first of all, let's determine who is referenced by whom

	for asn1_defined_type in module_dict['types']:
		for member in get_members(module_dict, asn1_defined_type):
			member_type = member['type']
			if member_type in module_dict['types']:
				if 'referenced_by' not in module_dict['types'][member_type]:
					module_dict['types'][member_type]['referenced_by'] = []
			
				module_dict['types'][member_type]['referenced_by'].append(asn1_defined_type)
			
			if member_type == 'SEQUENCE OF':
				sequence_of_type = member['element']['type']
				if sequence_of_type in module_dict['types']:
					if 'sequence_of_in' not in module_dict['types'][sequence_of_type]:
						module_dict['types'][sequence_of_type]['sequence_of_in'] = []
				
					module_dict['types'][sequence_of_type]['sequence_of_in'].append(asn1_defined_type)

	main_entity = 'EntidadeResultadoRDV'
	main_table_name = main_entity[0].lower() + main_entity[1:]
	# keep name but lowercase the first letter for the table name
	schema = create_schema(module_dict, main_entity, create_new_table = True, table_name = main_table_name)

	# with open('schema.json', 'w') as fp:
	# 	json.dump(schema, fp, indent = 2)

	# manually add the key to the main entity table, since it is not defined in the ASN.1 module
	# this assumes that each ballot, in each election, is uniquely identified by the rdv
	# ie, vote location, election identifier and phase of the election.
	schema['tables'][0]['primary_key'] = ['rdv']


	# add primary key to other tables
	for t in schema['tables']:
		if t['name'] == 'eleicoes':
			t['primary_key'] = ['idEleicao', 'origemVotosSA', 'tipoCedulaSA']
			next(col for col in t['columns'] if col['name'] == 'origemVotosSA')['default'] = "'N/A'"
			next(col for col in t['columns'] if col['name'] == 'tipoCedulaSA')['default'] = "'N/A'"

			# check if the combination of nulls is valid in the 'eleicoes' table (it was derived from a UNION type)
			t['restrictions'] = {
				'kind': 'table',
				'fields': {
					'eleicoes': {
						'kind': 'leaf',
						'checks': [
							"(tipoCedulaSA = 'N/A') = (origemVotosSA = 'N/A')",
						]
					}
				}
			}

		elif t['name'] == 'votosCargos':
			# t['primary_key'] = ['idCargo']
			union_key_def = next((type_def for type_def in schema['types'] if type_def['name'] == 'CodigoCargoConsulta'), None)

			CargoConstitucional_def = asn1_definitions[module_name]['types']['CargoConstitucional']
			NumeroCargoConsultaLivre_def = asn1_definitions[module_name]['types']['NumeroCargoConsultaLivre']
			
			CodigoCargoConsulta = {
				'enum_type': {
					'name': "idCargo_typeEnum",
					'sqltype': 'CodigoCargoConsulta_typeEnum'
				},
				'value_type': {
					'name': "idCargo_value",
					'sqltype': 'CodigoCargoConsulta_value'
				}
			}
			
			schema['types'].append({
				'name': CodigoCargoConsulta['enum_type']['sqltype'],
				'sqltype': 'ENUM',
				'values': [member['name'] for member in union_key_def['members']]
			})

			schema['types'].append({
				'name': CodigoCargoConsulta['value_type']['sqltype'],
				'sqltype': "UTINYINT"
			})

			# remove the original idCargo column from the table
			t['columns'] = [c for c in t['columns'] if c['name'] != 'idCargo']
			# add fields to the table for the union key
			t['columns'].insert(0, CodigoCargoConsulta['enum_type'])
			t['columns'].insert(1, CodigoCargoConsulta['value_type'])

			t['primary_key'] = [
				CodigoCargoConsulta['enum_type']['name'],
				CodigoCargoConsulta['value_type']['name']
			]

			possible_numeric_values = ", ".join([str(v[1]) for v in CargoConstitucional_def['values']])

			checks = [
				f"{CodigoCargoConsulta['enum_type']['name']} != 'CargoConstitucional' OR {CodigoCargoConsulta['value_type']['name']} IN ({possible_numeric_values})",
				f"{CodigoCargoConsulta['enum_type']['name']} != 'NumeroCargoConsultaLivre' OR {CodigoCargoConsulta['value_type']['name']} BETWEEN {NumeroCargoConsultaLivre_def['restricted-to'][0][0]} AND {NumeroCargoConsultaLivre_def['restricted-to'][0][1]}"
			]

			# add restrictions related to the union key to the table
			t['restrictions'] = {
				'kind': 'table',
				'fields': {
					f'{union_key_def["name"]}_type': {
						'kind': 'leaf',
						'checks': checks
					}
				}
			}

	solve_references(schema)

	solve_restrictions(schema)

	# with open('schema_final.json', 'w') as fp:
	# 	json.dump(schema, fp, indent = 2)

	# with open('result.json', 'w') as fp:
	# 	json.dump(module_dict, fp, indent = 2)

	env = jinja2.Environment(loader=jinja2.FileSystemLoader('.'))
	template = env.get_template(jinja_template)

	with open(sql_file, 'w') as f:
		f.write(template.render(**schema))

# main function - parameters: asn1_file, sql_file
if __name__ == "__main__":
	import sys

	if len(sys.argv) != 4:
		print("Usage: python asn1_to_sql.py <asn1_file> <sql_file> <jinja_template>")
		sys.exit(1)

	asn1_file = sys.argv[1]
	sql_file = sys.argv[2]
	jinja_template = sys.argv[3]

	asn1_to_sql(asn1_file, sql_file, jinja_template)