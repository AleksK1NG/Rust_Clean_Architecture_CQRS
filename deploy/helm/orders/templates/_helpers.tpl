{{/* Shared labels for chart resources. */}}
{{- define "orders.labels" -}}
app.kubernetes.io/part-of: orders
app.kubernetes.io/managed-by: {{ .Release.Service }}
helm.sh/chart: {{ .Chart.Name }}-{{ .Chart.Version }}
{{- end }}

{{/* Component PVC with name and size parameters. */}}
{{- define "orders.pvc" -}}
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
  name: {{ .name }}-data
  labels:
    app.kubernetes.io/name: {{ .name }}
    {{- include "orders.labels" .root | nindent 4 }}
spec:
  accessModes: [ReadWriteOnce]
  resources:
    requests:
      storage: {{ .size }}
{{- end }}

{{/* Init container that sets data-volume ownership for the runtime UID. */}}
{{- define "orders.chownInit" -}}
- name: chown-data
  image: {{ .root.Values.initImage }}
  command: ["chown", "-R", "{{ .uid }}:{{ .uid }}", "{{ .path }}"]
  securityContext:
    runAsUser: 0
  volumeMounts:
    - name: data
      mountPath: {{ .path }}
{{- end }}
