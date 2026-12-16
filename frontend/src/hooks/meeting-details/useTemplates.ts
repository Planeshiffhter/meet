import { useState, useEffect, useCallback } from 'react';
import { invoke as invokeTauri } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { defaultTemplate, STANDARD_TEMPLATE } from '@/lib/template-preference';
import Analytics from '@/lib/analytics';

export interface TemplateInfo {
  id: string;
  name: string;
  description: string;
}

export function useTemplates() {
  const [availableTemplates, setAvailableTemplates] = useState<TemplateInfo[]>([]);
  const [selectedTemplate, setSelectedTemplate] = useState<string>(STANDARD_TEMPLATE);

  // Fetch available templates on mount
  useEffect(() => {
    let active = true;
    const fetchTemplates = async () => {
      try {
        const templates = await invokeTauri<TemplateInfo[]>('api_list_templates');
        if (!active) return;
        setAvailableTemplates(templates);
        setSelectedTemplate(defaultTemplate(templates));
      } catch (error) {
        console.error('Failed to fetch templates:', error);
      }
    };
    fetchTemplates();
    return () => { active = false; };
  }, []);

  const handleTemplateSaved = useCallback((template: TemplateInfo) => {
    setAvailableTemplates((items) => [
      ...items.filter((item) => item.id !== template.id),
      template,
    ].sort((left, right) => left.name.localeCompare(right.name)));
    setSelectedTemplate(template.id);
  }, []);

  // Handle template selection
  const handleTemplateSelection = useCallback((templateId: string, templateName: string) => {
    setSelectedTemplate(templateId);
    toast.success('Template selected', {
      description: `Using "${templateName}" template for summary generation`,
    });
    Analytics.trackFeatureUsed('template_selected');
  }, []);

  return {
    availableTemplates,
    selectedTemplate,
    handleTemplateSelection,
    handleTemplateSaved,
  };
}
